import { usePageSwipe } from "../../lib/usePageSwipe";
import { tr } from "../../lib/i18n";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlignLeft,
  BookOpen,
  Columns2,
  FileText,
  Maximize2,
  MessageSquare,
  MoveHorizontal,
  PenTool,
  ScanText,
  ScrollText,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import * as pdfjsLib from "pdfjs-dist";
import { renderPdfCoverDataUrl } from "../../lib/pdfCoverGenerator";
import {
  acquirePdfDocument,
  renderPdfPageToPngBytes,
} from "../../lib/pdfDocumentCache";
import {
  applyAdaptiveTextLayerGapBridging,
  capturePdfHighlightRange,
  getPdfHighlightBoxStyle,
  projectPdfPageHighlights,
} from "../../lib/pdfInkEngine";
import {
  type Note,
  type OcrPageResult,
  type PdfHighlightRange,
  type TocNode,
  getOcrPage,
  ocrPdfPageBytes,
  saveBookCover,
} from "../../lib/tauri";
import { OcrPopoverControl } from "./OcrPopoverControl";
import { OcrTextLayerOverlay } from "./OcrTextLayerOverlay";
import { PdfInkLayer, type PdfInkLayerHandle } from "./PdfInkLayer";
import {
  DEFAULT_INK_TOOL_STATE,
  PdfInkToolbar,
  type PdfInkToolState,
} from "./PdfInkToolbar";

type PdfLayoutMode = "single" | "double" | "scroll";
type PdfZoomMode = "fit-width" | "fit-page" | "custom";

export interface PdfSelectionPayload {
  text: string;
  pageIndex: number;
  pdfRange: PdfHighlightRange;
  rect: { left: number; top: number; bottom: number; width: number };
}

interface PdfCanvasViewerProps {
  motion?: "slide" | "curl" | "none";
  rtl?: boolean;
  bookId: string;
  protocolOrigin: string;
  currentPage: number; // 0-based index
  hasCover: boolean;
  notes?: Note[];
  onSwitchToReflow?: () => void;
  onInkActive: (active: boolean) => void;
  onTotalPagesLoaded?: (total: number) => void;
  onOutlineLoaded?: (nodes: TocNode[]) => void;
  onChangePage?: (page: number) => void;
  onCoverSaved?: (coverHash: string) => void;
  onTextSelected?: (payload: PdfSelectionPayload) => void;
  onClickHighlightNote?: (note: Note) => void;
  onStatus?: (msg: string) => void;
}

interface RawOutlineItem {
  title: string;
  dest: string | unknown[] | null;
  items?: RawOutlineItem[];
}

function computePdfSpreadPages(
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

async function resolveOutlineDestToPageIndex(
  doc: pdfjsLib.PDFDocumentProxy,
  dest: string | unknown[] | null,
): Promise<number | null> {
  if (!dest) return null;
  try {
    let destArray: unknown[] | null = null;
    if (typeof dest === "string") {
      destArray = await doc.getDestination(dest);
    } else if (Array.isArray(dest)) {
      destArray = dest;
    }
    if (!destArray || destArray.length === 0) return null;
    const ref = destArray[0];
    if (typeof ref === "number" && Number.isFinite(ref)) {
      return Math.max(0, Math.min(Math.floor(ref), doc.numPages - 1));
    }
    if (ref && typeof ref === "object") {
      const idx = await doc.getPageIndex(
        ref as Parameters<pdfjsLib.PDFDocumentProxy["getPageIndex"]>[0],
      );
      if (idx >= 0 && idx < doc.numPages) return idx;
    }
  } catch {
    return null;
  }
  return null;
}

async function convertPdfOutline(
  doc: pdfjsLib.PDFDocumentProxy,
  items: RawOutlineItem[],
  prefix = "pdf-toc",
): Promise<TocNode[]> {
  const result: TocNode[] = [];
  for (let i = 0; i < items.length; i++) {
    const item = items[i];
    const id = `${prefix}-${i}`;
    const pageIdx = await resolveOutlineDestToPageIndex(doc, item.dest);
    const children =
      item.items && item.items.length > 0
        ? await convertPdfOutline(doc, item.items, id)
        : [];
    result.push({
      id,
      label: item.title?.trim() || tr("Halaman {0}", (pageIdx ?? 0) + 1),
      href: pageIdx !== null ? `page:${pageIdx + 1}` : "",
      section_index: pageIdx,
      children,
    });
  }
  return result;
}

interface PdfPageSurfaceProps {
  bookId: string;
  pdfDoc: pdfjsLib.PDFDocumentProxy;
  pageNumber: number; // 1-based
  scale: number;
  baseWidth: number;
  baseHeight: number;
  lazy?: boolean;
  notes: Note[];
  inkToolState: PdfInkToolState;
  registerInkRef?: (
    pageIndex: number,
    handle: PdfInkLayerHandle | null,
  ) => void;
  onAutoActivatePen?: () => void;
  onHistoryChange?: (
    pageIndex: number,
    canUndo: boolean,
    canRedo: boolean,
  ) => void;
  onTextSelected?: (payload: PdfSelectionPayload) => void;
  onClickHighlightNote?: (note: Note) => void;
  onRenderState?: (rendering: boolean) => void;
  ocrResult?: OcrPageResult | null;
  showOcrLayer?: boolean;
  showOcrBoxes?: boolean;
  onScannedDetected?: (pageIndex: number, isScanned: boolean) => void;
}

function PdfPageSurface({
  bookId,
  pdfDoc,
  pageNumber,
  scale,
  baseWidth,
  baseHeight,
  lazy = false,
  notes,
  inkToolState,
  registerInkRef,
  onAutoActivatePen,
  onHistoryChange,
  onTextSelected,
  onClickHighlightNote,
  onRenderState,
  ocrResult,
  showOcrLayer = true,
  showOcrBoxes = false,
  onScannedDetected,
}: PdfPageSurfaceProps) {
  const pageIndex = pageNumber - 1;
  const wrapperRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const textLayerRef = useRef<HTMLDivElement | null>(null);
  const [viewport, setViewport] = useState<pdfjsLib.PageViewport | null>(null);
  const [shouldRender, setShouldRender] = useState(!lazy);
  const [renderedSize, setRenderedSize] = useState<{
    width: number;
    height: number;
  }>({
    width: Math.max(120, Math.floor(baseWidth * scale)),
    height: Math.max(160, Math.floor(baseHeight * scale)),
  });

  useEffect(() => {
    setRenderedSize({
      width: Math.max(120, Math.floor(baseWidth * scale)),
      height: Math.max(160, Math.floor(baseHeight * scale)),
    });
  }, [baseWidth, baseHeight, scale]);

  useEffect(() => {
    if (!lazy) {
      setShouldRender(true);
      return;
    }
    const el = wrapperRef.current;
    if (!el) return;

    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) {
            setShouldRender(true);
            return;
          }
        }
      },
      { rootMargin: "650px 0px" },
    );
    observer.observe(el);
    return () => observer.disconnect();
  }, [lazy]);

  useEffect(() => {
    if (!shouldRender) return;
    let cancelled = false;
    let activeRender: pdfjsLib.RenderTask | null = null;
    let activeTextLayer: pdfjsLib.TextLayer | null = null;

    onRenderState?.(true);

    pdfDoc
      .getPage(pageNumber)
      .then(async (page) => {
        if (cancelled || !canvasRef.current) return;
        const dpr = window.devicePixelRatio || 1;
        const vp = page.getViewport({ scale });
        const widthPx = Math.floor(vp.width);
        const heightPx = Math.floor(vp.height);

        setViewport(vp);
        setRenderedSize({ width: widthPx, height: heightPx });

        const canvas = canvasRef.current;
        const ctx = canvas.getContext("2d");
        if (!ctx) return;

        canvas.width = Math.floor(vp.width * dpr);
        canvas.height = Math.floor(vp.height * dpr);
        canvas.style.width = `${widthPx}px`;
        canvas.style.height = `${heightPx}px`;

        activeRender = page.render({
          canvasContext: ctx,
          viewport: vp,
          transform: dpr !== 1 ? [dpr, 0, 0, dpr, 0, 0] : undefined,
          canvas,
        });
        await activeRender.promise;
        if (cancelled) return;

        const textContainer = textLayerRef.current;
        if (textContainer) {
          textContainer.replaceChildren();
          textContainer.style.setProperty("--scale-factor", String(vp.scale));
          textContainer.style.setProperty(
            "--total-scale-factor",
            String(vp.scale),
          );
          textContainer.style.width = `${widthPx}px`;
          textContainer.style.height = `${heightPx}px`;

          activeTextLayer = new pdfjsLib.TextLayer({
            textContentSource: page.streamTextContent(),
            container: textContainer,
            viewport: vp,
          });
          await activeTextLayer.render();
          if (!cancelled) {
            // Adaptive TextLayer line-height gap-bridging (applies on all OSes)
            applyAdaptiveTextLayerGapBridging(textContainer);
            const nativeLen = (textContainer.textContent ?? "").replace(
              /\s+/g,
              "",
            ).length;
            onScannedDetected?.(pageIndex, nativeLen < 12);
          }
        }
      })
      .catch((err: unknown) => {
        if (
          !cancelled &&
          !String(err).includes("RenderingCancelled") &&
          !String(err).includes("AbortException")
        ) {
          console.error(`PDF page ${pageNumber} render error:`, err);
        }
      })
      .finally(() => {
        if (!cancelled) onRenderState?.(false);
      });

    return () => {
      cancelled = true;
      activeRender?.cancel();
      activeTextLayer?.cancel();
    };
  }, [pdfDoc, pageNumber, scale, shouldRender, onRenderState]);

  const projectedHighlights = useMemo(() => {
    if (!viewport || notes.length === 0) return [];
    return projectPdfPageHighlights(notes, pageIndex, viewport);
  }, [notes, pageIndex, viewport]);

  const handleTextMouseUp = useCallback(
    (e: React.MouseEvent<HTMLDivElement>) => {
      if (inkToolState.tool !== "read" || !viewport) return;
      const wrapper = wrapperRef.current;
      const textLayer = textLayerRef.current;
      if (!wrapper || !textLayer) return;

      const sel = window.getSelection();
      if (!sel || sel.isCollapsed || sel.rangeCount === 0) {
        // Simple click (no drag selection): hit-test projected PDF highlights cleanly
        if (onClickHighlightNote && projectedHighlights.length > 0) {
          const wRect = wrapper.getBoundingClientRect();
          const lx = e.clientX - wRect.left;
          const ly = e.clientY - wRect.top;
          for (const hl of projectedHighlights) {
            const hit = hl.rects.some(
              (r) =>
                lx >= r.left - 2 &&
                lx <= r.left + r.width + 2 &&
                ly >= r.top - 2 &&
                ly <= r.top + r.height + 2,
            );
            if (hit) {
              onClickHighlightNote(hl.note);
              return;
            }
          }
        }
        return;
      }
      if (!onTextSelected) return;
      const text = sel.toString().trim();
      if (!text) return;

      const range = sel.getRangeAt(0);
      if (!wrapper.contains(range.commonAncestorContainer)) return;

      const pdfRange = capturePdfHighlightRange(
        range,
        pageIndex,
        wrapper,
        viewport,
      );
      if (!pdfRange) return;

      const bounding = range.getBoundingClientRect();
      onTextSelected({
        text,
        pageIndex,
        pdfRange,
        rect: {
          left: bounding.left,
          top: bounding.top,
          bottom: bounding.bottom,
          width: bounding.width,
        },
      });
    },
    [
      inkToolState.tool,
      onClickHighlightNote,
      onTextSelected,
      pageIndex,
      projectedHighlights,
      viewport,
    ],
  );

  const handleInkRef = useCallback(
    (handle: PdfInkLayerHandle | null) => {
      registerInkRef?.(pageIndex, handle);
    },
    [pageIndex, registerInkRef],
  );

  const handleHistoryChange = useCallback(
    (canUndo: boolean, canRedo: boolean) => {
      onHistoryChange?.(pageIndex, canUndo, canRedo);
    },
    [onHistoryChange, pageIndex],
  );

  return (
    <div
      ref={wrapperRef}
      data-pdf-page={pageIndex}
      onPointerDown={(e) => {
        // Stylus auto-switch even when touching the TextLayer in Read Mode
        if (inkToolState.tool === "read" && e.pointerType === "pen") {
          onAutoActivatePen?.();
        }
      }}
      className="relative shrink-0 overflow-hidden rounded-lg border bg-white shadow-lg"
      style={{
        width: `${renderedSize.width}px`,
        height: `${renderedSize.height}px`,
        borderColor: "var(--hr-border-subtle)",
      }}
    >
      {shouldRender ? (
        <>
          <canvas ref={canvasRef} className="block" />

          {/* Zoom-invariant PDF Text Highlights visual layer (z-[1], pointer-events-none — never blocks TextLayer) */}
          {projectedHighlights.length > 0 && (
            <div className="pointer-events-none absolute inset-0 z-[1]">
              {projectedHighlights.map((hl) => (
                <div key={hl.note.id}>
                  {hl.rects.map((r, i) => (
                    <div
                      key={`${hl.note.id}-${i}`}
                      className="pointer-events-none absolute"
                      style={{
                        left: `${r.left}px`,
                        top: `${r.top}px`,
                        width: `${r.width}px`,
                        height: `${r.height}px`,
                        ...getPdfHighlightBoxStyle(
                          hl.note.highlight_style,
                          hl.note.color_hex,
                        ),
                      }}
                    />
                  ))}
                </div>
              ))}
            </div>
          )}

          <div
            ref={textLayerRef}
            onMouseUp={handleTextMouseUp}
            className="hr-pdf-text-layer"
            style={{
              pointerEvents:
                inkToolState.tool === "read" && !(showOcrLayer && ocrResult)
                  ? "auto"
                  : "none",
            }}
          />

          {/* Local Offline OCR Selectable Text Overlay (for scanned PDF pages) */}
          {showOcrLayer && ocrResult && inkToolState.tool === "read" && (
            <div onMouseUp={handleTextMouseUp} className="absolute inset-0">
              <OcrTextLayerOverlay
                ocrResult={ocrResult}
                widthPx={renderedSize.width}
                heightPx={renderedSize.height}
                showBoxes={showOcrBoxes}
              />
            </div>
          )}

          {/* Interactive PDF Note Badges mounted in sibling z-[4] overlay above TextLayer */}
          {projectedHighlights.some((hl) => hl.badgePos) && (
            <div className="pointer-events-none absolute inset-0 z-[4]">
              {projectedHighlights.map((hl) =>
                hl.badgePos ? (
                  <button
                    key={`badge-${hl.note.id}`}
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      onClickHighlightNote?.(hl.note);
                    }}
                    title={hl.note.note_content}
                    className="pointer-events-auto absolute flex h-4.5 w-4.5 items-center justify-center rounded-full border shadow-sm transition-transform hover:scale-110"
                    style={{
                      left: `${hl.badgePos.left}px`,
                      top: `${hl.badgePos.top}px`,
                      backgroundColor: "var(--hr-elevated)",
                      borderColor: hl.note.color_hex,
                      color: "var(--hr-text)",
                    }}
                  >
                    <MessageSquare className="h-2.5 w-2.5" />
                  </button>
                ) : null,
              )}
            </div>
          )}

          {/* Vector Ink Canvas Overlay (enabled on ALL PDFs, crisp DPR, zero drift) */}
          <PdfInkLayer
            ref={handleInkRef}
            bookId={bookId}
            pageIndex={pageIndex}
            widthPx={renderedSize.width}
            heightPx={renderedSize.height}
            toolState={inkToolState}
            onAutoActivatePen={onAutoActivatePen}
            onHistoryChange={handleHistoryChange}
          />
        </>
      ) : (
        <div
          className="flex h-full w-full items-center justify-center text-xs"
          style={{
            backgroundColor: "var(--hr-surface)",
            color: "var(--hr-text-faint)",
          }}
        >
          {tr("Halaman")} {pageNumber}
        </div>
      )}
    </div>
  );
}

export function PdfCanvasViewer({
  motion,
  rtl,
  bookId,
  protocolOrigin,
  currentPage,
  hasCover,
  notes = [],
  onSwitchToReflow,
  onInkActive,
  onTotalPagesLoaded,
  onOutlineLoaded,
  onChangePage,
  onCoverSaved,
  onTextSelected,
  onClickHighlightNote,
  onStatus,
}: PdfCanvasViewerProps) {
  const stageRef = useRef<HTMLDivElement | null>(null);
  const coverAttemptedRef = useRef<Set<string>>(new Set());
  const internalScrollPageRef = useRef<number | null>(null);
  const inkRefsMap = useRef<Map<number, PdfInkLayerHandle>>(new Map());

  const [pdfDoc, setPdfDoc] = useState<pdfjsLib.PDFDocumentProxy | null>(null);
  const [ocrByPage, setOcrByPage] = useState<
    Record<number, OcrPageResult | null>
  >({});
  const [scannedByPage, setScannedByPage] = useState<Record<number, boolean>>(
    {},
  );
  const [showOcrLayer, setShowOcrLayer] = useState<boolean>(true);
  const [showOcrBoxes, setShowOcrBoxes] = useState<boolean>(false);
  const [quickScanning, setQuickScanning] = useState<boolean>(false);
  const [baseSize, setBaseSize] = useState<{ width: number; height: number }>({
    width: 612,
    height: 792,
  });
  const [stageSize, setStageSize] = useState<{ width: number; height: number }>(
    {
      width: 900,
      height: 720,
    },
  );
  const [layoutMode, setLayoutMode] = useState<PdfLayoutMode>("single");
  const [startFromEven, setStartFromEven] = useState<boolean>(true);
  const [zoomMode, setZoomMode] = useState<PdfZoomMode>("fit-width");
  const [customScale, setCustomScale] = useState<number>(1.35);
  const [error, setError] = useState<string | null>(null);
  const [rendering, setRendering] = useState<boolean>(false);

  // PDF Vector Ink toolbar state (available on ALL PDFs!)
  const [inkToolbarOpen, setInkToolbarOpen] = useState(false);
  const [inkToolState, setInkToolState] = useState<PdfInkToolState>(
    DEFAULT_INK_TOOL_STATE,
  );
  const [historyByPage, setHistoryByPage] = useState<
    Record<number, { canUndo: boolean; canRedo: boolean }>
  >({});

  useEffect(() => {
    onInkActive(inkToolState.tool !== "read");
    return () => onInkActive(false);
  }, [inkToolState.tool, onInkActive]);

  const registerInkRef = useCallback(
    (pageIdx: number, handle: PdfInkLayerHandle | null) => {
      if (handle) {
        inkRefsMap.current.set(pageIdx, handle);
      } else {
        inkRefsMap.current.delete(pageIdx);
      }
    },
    [],
  );

  const handleHistoryChange = useCallback(
    (pageIdx: number, canUndo: boolean, canRedo: boolean) => {
      setHistoryByPage((prev) => {
        const cur = prev[pageIdx];
        if (cur && cur.canUndo === canUndo && cur.canRedo === canRedo) {
          return prev;
        }
        return { ...prev, [pageIdx]: { canUndo, canRedo } };
      });
    },
    [],
  );

  const handleAutoActivatePen = useCallback(() => {
    setInkToolbarOpen(true);
    setInkToolState((prev) => ({
      ...prev,
      tool: prev.tool === "read" ? "pen" : prev.tool,
    }));
  }, []);

  const currentHistory = historyByPage[currentPage] ?? {
    canUndo: false,
    canRedo: false,
  };

  const handleUndo = useCallback(() => {
    inkRefsMap.current.get(currentPage)?.undo();
  }, [currentPage]);

  const handleRedo = useCallback(() => {
    inkRefsMap.current.get(currentPage)?.redo();
  }, [currentPage]);

  const handleClearPage = useCallback(() => {
    inkRefsMap.current.get(currentPage)?.clearPage();
  }, [currentPage]);

  // Ctrl+Z / Ctrl+Y shortcuts when ink mode is open
  useEffect(() => {
    if (!inkToolbarOpen) return;
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT")
      ) {
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z") {
        e.preventDefault();
        if (e.shiftKey) handleRedo();
        else handleUndo();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "y") {
        e.preventDefault();
        handleRedo();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [handleRedo, handleUndo, inkToolbarOpen]);

  useEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    const update = () => {
      setStageSize({
        width: Math.max(1, el.clientWidth - 48),
        height: Math.max(1, el.clientHeight - 48),
      });
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    let cancelled = false;
    let releaseDoc: (() => void) | null = null;
    setError(null);
    setPdfDoc(null);
    setOcrByPage({});
    setScannedByPage({});

    void (async () => {
      try {
        const acquired = await acquirePdfDocument(bookId, protocolOrigin);
        if (cancelled) {
          acquired.release();
          return;
        }
        releaseDoc = acquired.release;
        const doc = acquired.doc;
        setPdfDoc(doc);
        onTotalPagesLoaded?.(doc.numPages);

        try {
          if (!hasCover && !coverAttemptedRef.current.has(bookId)) {
            coverAttemptedRef.current.add(bookId);
            const dataUrl = await renderPdfCoverDataUrl(doc);
            if (dataUrl && !cancelled) {
              const hash = await saveBookCover(bookId, dataUrl);
              if (hash && !cancelled) {
                onCoverSaved?.(hash);
              }
            }
          }
        } catch {
          // Non-fatal
        }

        try {
          const rawOutline = await doc.getOutline();
          if (!cancelled && rawOutline && rawOutline.length > 0) {
            const tocNodes = await convertPdfOutline(
              doc,
              rawOutline as unknown as RawOutlineItem[],
            );
            if (!cancelled && tocNodes.length > 0) {
              onOutlineLoaded?.(tocNodes);
            }
          }
        } catch {
          // Optional outline
        }
      } catch (err: unknown) {
        if (!cancelled) {
          const msg = err instanceof Error ? err.message : String(err);
          setError(tr("Gagal membuka PDF: {0}", msg));
        }
      }
    })();

    return () => {
      cancelled = true;
      releaseDoc?.();
    };
  }, [
    bookId,
    protocolOrigin,
    hasCover,
    onTotalPagesLoaded,
    onOutlineLoaded,
    onCoverSaved,
  ]);

  const effectiveScale = useMemo(() => {
    const gapAllowance = layoutMode === "double" ? 16 : 0;
    const cols = layoutMode === "double" ? 2 : 1;
    if (zoomMode === "fit-width") {
      const availWidth = Math.max(1, (stageSize.width - gapAllowance) / cols);
      return Math.max(
        0.01,
        Math.min(2.6, Number((availWidth / baseSize.width).toFixed(3))),
      );
    }
    if (zoomMode === "fit-page") {
      const availWidth = Math.max(1, (stageSize.width - gapAllowance) / cols);
      const scaleW = availWidth / baseSize.width;
      const scaleH = stageSize.height / baseSize.height;
      return Math.max(
        0.01,
        Math.min(2.6, Number(Math.min(scaleW, scaleH).toFixed(3))),
      );
    }
    return customScale;
  }, [zoomMode, customScale, layoutMode, stageSize, baseSize]);

  const totalPages = pdfDoc?.numPages ?? 0;

  // A landscape page in a portrait PDF must still fit the phone.
  useEffect(() => {
    if (
      !pdfDoc ||
      layoutMode !== "single" ||
      currentPage < 0 ||
      currentPage >= totalPages
    )
      return;
    let stale = false;
    void pdfDoc
      .getPage(currentPage + 1)
      .then((page) => {
        if (stale) return;
        const { width, height } = page.getViewport({ scale: 1 });
        setBaseSize((old) =>
          old.width === width && old.height === height
            ? old
            : { width, height },
        );
      })
      .catch(() => undefined);
    return () => {
      stale = true;
    };
  }, [pdfDoc, layoutMode, currentPage, totalPages]);

  const spreadPages = useMemo(
    () => computePdfSpreadPages(currentPage, totalPages, startFromEven),
    [currentPage, totalPages, startFromEven],
  );

  // Load cached OCR results for currently visible PDF pages
  useEffect(() => {
    if (!pdfDoc) return;
    const targets = layoutMode === "double" ? spreadPages : [currentPage];
    let cancelled = false;
    for (const pIdx of targets) {
      if (pIdx < 0 || pIdx >= totalPages || ocrByPage[pIdx] !== undefined) {
        continue;
      }
      void getOcrPage(bookId, pIdx)
        .then((res) => {
          if (!cancelled) {
            setOcrByPage((prev) => ({ ...prev, [pIdx]: res }));
          }
        })
        .catch(() => undefined);
    }
    return () => {
      cancelled = true;
    };
  }, [
    bookId,
    currentPage,
    layoutMode,
    ocrByPage,
    pdfDoc,
    spreadPages,
    totalPages,
  ]);

  const pageSwipe = usePageSwipe({
    motion,
    rtl,
    enabled:
      layoutMode !== "scroll" &&
      zoomMode !== "custom" &&
      inkToolState.tool === "read" &&
      Boolean(pdfDoc && onChangePage),
    pageKey: bookId + ":" + currentPage + ":" + layoutMode,

    canStep: (delta) =>
      delta > 0
        ? (layoutMode === "double"
            ? (spreadPages.at(-1) ?? currentPage)
            : currentPage) <
          totalPages - 1
        : (layoutMode === "double"
            ? (spreadPages[0] ?? currentPage)
            : currentPage) > 0,
    step: (delta) => {
      const edge =
        layoutMode === "double"
          ? delta > 0
            ? spreadPages.at(-1)
            : spreadPages[0]
          : currentPage;
      onChangePage?.((edge ?? currentPage) + delta);
    },
  });

  const handleScannedDetected = useCallback(
    (pageIdx: number, isScanned: boolean) => {
      setScannedByPage((prev) =>
        prev[pageIdx] === isScanned ? prev : { ...prev, [pageIdx]: isScanned },
      );
    },
    [],
  );

  const handleRecognizePdfPage = useCallback(
    async (pageIdx: number, engine: string | null, lang: string | null) => {
      if (!pdfDoc) {
        throw new Error(tr("Dokumen PDF belum siap."));
      }
      const { bytes } = await renderPdfPageToPngBytes(pdfDoc, pageIdx + 1, 2.2);
      const res = await ocrPdfPageBytes(bookId, pageIdx, bytes, engine, lang);
      setOcrByPage((prev) => ({ ...prev, [pageIdx]: res }));
      return res;
    },
    [bookId, pdfDoc],
  );

  const handleQuickScanCurrent = useCallback(async () => {
    if (quickScanning) return;
    setQuickScanning(true);
    try {
      const res = await handleRecognizePdfPage(currentPage, null, null);
      setShowOcrLayer(true);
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
      onStatus?.(tr("Teks pada halaman ini belum dapat dikenali."));
    } finally {
      setQuickScanning(false);
    }
  }, [currentPage, handleRecognizePdfPage, onStatus, quickScanning]);

  useEffect(() => {
    if (layoutMode !== "double" || !onChangePage || totalPages <= 0) return;
    const onKeyDown = (e: KeyboardEvent) => {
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
        const cur = computePdfSpreadPages(
          currentPage,
          totalPages,
          startFromEven,
        );
        const next = (cur[cur.length - 1] ?? currentPage) + 1;
        if (next < totalPages) onChangePage(next);
      } else if (e.key === "ArrowLeft" || e.key === "PageUp") {
        e.preventDefault();
        e.stopPropagation();
        const cur = computePdfSpreadPages(
          currentPage,
          totalPages,
          startFromEven,
        );
        const prev = (cur[0] ?? currentPage) - 1;
        if (prev >= 0) onChangePage(prev);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [currentPage, layoutMode, onChangePage, startFromEven, totalPages]);

  useEffect(() => {
    if (layoutMode !== "scroll" || !stageRef.current) return;
    if (internalScrollPageRef.current === currentPage) {
      internalScrollPageRef.current = null;
      return;
    }
    const target = stageRef.current.querySelector<HTMLElement>(
      `[data-pdf-page="${currentPage}"]`,
    );
    if (target) {
      target.scrollIntoView({ behavior: "smooth", block: "start" });
    }
  }, [currentPage, layoutMode, pdfDoc]);

  const handleContinuousScroll = useCallback(() => {
    if (layoutMode !== "scroll" || !stageRef.current || !onChangePage) return;
    const stage = stageRef.current;
    const stageRect = stage.getBoundingClientRect();
    const midY = stageRect.top + stageRect.height * 0.35;
    const nodes = stage.querySelectorAll<HTMLElement>("[data-pdf-page]");
    let closestPage = currentPage;
    let closestDist = Number.POSITIVE_INFINITY;
    nodes.forEach((node) => {
      const rect = node.getBoundingClientRect();
      const dist = Math.abs(rect.top - midY);
      if (rect.top <= midY && rect.bottom >= midY) {
        closestPage = Number(node.dataset.pdfPage ?? "0");
        closestDist = 0;
      } else if (dist < closestDist) {
        closestDist = dist;
        closestPage = Number(node.dataset.pdfPage ?? "0");
      }
    });
    if (closestPage !== currentPage) {
      internalScrollPageRef.current = closestPage;
      onChangePage(closestPage);
    }
  }, [currentPage, layoutMode, onChangePage]);

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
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
              ] as { id: PdfLayoutMode; label: string; icon: React.ReactNode }[]
            ).map((mode) => (
              <button
                key={mode.id}
                type="button"
                onClick={() => setLayoutMode(mode.id)}
                className="hr-segment-btn"
                data-active={layoutMode === mode.id}
              >
                {mode.icon}
                <span>{mode.label}</span>
              </button>
            ))}
          </div>

          {layoutMode === "double" && (
            <button
              type="button"
              onClick={() => setStartFromEven((v) => !v)}
              title={tr(
                "Mulai spread dari halaman genap (halaman 1 tampil sendiri)",
              )}
              className="hr-btn-ghost"
              data-active={startFromEven}
            >
              <BookOpen className="h-3.5 w-3.5" />
              <span>{tr("Sampul solo")}</span>
            </button>
          )}

          <button
            type="button"
            onClick={() => {
              setInkToolbarOpen((open) => {
                const next = !open;
                if (!next) {
                  setInkToolState((s) => ({ ...s, tool: "read" }));
                } else {
                  setInkToolState((s) => ({
                    ...s,
                    tool: s.tool === "read" ? "pen" : s.tool,
                  }));
                }
                return next;
              });
            }}
            title={tr("Mode Anotasi Tinta & Bentuk Vektor")}
            className="hr-btn-ghost"
            data-active={inkToolbarOpen}
          >
            <PenTool className="h-3.5 w-3.5" />
            <span>{tr("Tinta PDF")}</span>
          </button>

          {onSwitchToReflow && (
            <div
              className="hr-segment -order-1 sm:order-none sm:ml-1"
              title={tr("Pilih tampilan halaman asli atau teks yang mengalir")}
            >
              <button
                type="button"
                className="hr-segment-btn"
                data-active={true}
              >
                <FileText className="h-3.5 w-3.5" />
                <span>{tr("Asli")}</span>
              </button>
              <button
                type="button"
                onClick={onSwitchToReflow}
                className="hr-segment-btn"
                data-active={false}
              >
                <AlignLeft className="h-3.5 w-3.5" />
                <span>{tr("Teks")}</span>
              </button>
            </div>
          )}

          {rendering && (
            <span
              className="ml-1 hidden text-[11px] xl:inline"
              style={{ color: "var(--hr-text-faint)" }}
            >
              {tr("Memuat…")}
            </span>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1">
          {totalPages > 0 && (
            <OcrPopoverControl
              pdf
              bookId={bookId}
              currentPage={currentPage}
              totalPages={totalPages}
              currentPageOcr={ocrByPage[currentPage] ?? null}
              showTextLayer={showOcrLayer}
              onToggleTextLayer={setShowOcrLayer}
              showBoxes={showOcrBoxes}
              onToggleBoxes={setShowOcrBoxes}
              onRecognizePage={handleRecognizePdfPage}
              onCacheCleared={() => setOcrByPage({})}
              onStatus={onStatus}
            />
          )}

          <button
            type="button"
            onClick={() => setZoomMode("fit-width")}
            className="hr-btn-ghost"
            data-active={zoomMode === "fit-width"}
          >
            <MoveHorizontal className="h-3.5 w-3.5" />
            <span>{tr("Fit lebar")}</span>
          </button>

          <button
            type="button"
            onClick={() => setZoomMode("fit-page")}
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
                setCustomScale(
                  Math.max(0.5, Number((effectiveScale - 0.15).toFixed(2))),
                );
              }}
              title={tr("Perkecil")}
              className="hr-icon-btn"
              style={{ width: 30, height: 30 }}
            >
              <ZoomOut className="h-3.5 w-3.5" />
            </button>
            <span
              className="w-11 text-center text-[12px] font-medium tabular-nums"
              style={{ color: "var(--hr-text-muted)" }}
            >
              {Math.round(effectiveScale * 100)}%
            </span>
            <button
              type="button"
              onClick={() => {
                setZoomMode("custom");
                setCustomScale(
                  Math.min(3.0, Number((effectiveScale + 0.15).toFixed(2))),
                );
              }}
              title={tr("Perbesar")}
              className="hr-icon-btn"
              style={{ width: 30, height: 30 }}
            >
              <ZoomIn className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      </div>

      {inkToolbarOpen && (
        <PdfInkToolbar
          state={inkToolState}
          canUndo={currentHistory.canUndo}
          canRedo={currentHistory.canRedo}
          onChange={(patch) =>
            setInkToolState((prev) => ({ ...prev, ...patch }))
          }
          onUndo={handleUndo}
          onRedo={handleRedo}
          onClearPage={handleClearPage}
        />
      )}

      <div
        ref={stageRef}
        {...pageSwipe}
        onScroll={layoutMode === "scroll" ? handleContinuousScroll : undefined}
        className="flex flex-1 flex-col items-center overflow-auto p-6"
      >
        {scannedByPage[currentPage] && !ocrByPage[currentPage] && pdfDoc && (
          <div
            className="mb-3 flex items-center gap-3 rounded-full border py-1 pr-1.5 pl-3.5 text-[12px]"
            style={{
              backgroundColor: "var(--hr-elevated)",
              borderColor: "var(--hr-border)",
              color: "var(--hr-text-muted)",
              boxShadow: "0 4px 14px rgba(0, 0, 0, 0.08)",
            }}
          >
            <ScanText className="h-3.5 w-3.5 shrink-0" />
            <span>
              {tr("Halaman")} {currentPage + 1} {tr("berupa gambar pindaian.")}
            </span>
            <button
              type="button"
              disabled={quickScanning}
              onClick={() => void handleQuickScanCurrent()}
              className="hr-btn-primary-sm h-7 px-3 text-[12px] disabled:opacity-45"
            >
              {quickScanning ? tr("Membaca…") : tr("Kenali teks")}
            </button>
          </div>
        )}

        {error ? (
          <div
            className="hr-card rounded-2xl px-5 py-4 text-xs"
            style={{ color: "var(--hr-red)" }}
          >
            {error}
          </div>
        ) : !pdfDoc ? (
          <div
            className="flex h-full items-center justify-center text-xs"
            style={{ color: "var(--hr-text-muted)" }}
          >
            {tr("Memuat dokumen…")}
          </div>
        ) : layoutMode === "scroll" ? (
          <div className="flex flex-col items-center gap-4 pb-10">
            {Array.from({ length: totalPages }, (_, idx) => (
              <PdfPageSurface
                key={idx}
                bookId={bookId}
                pdfDoc={pdfDoc}
                pageNumber={idx + 1}
                scale={effectiveScale}
                baseWidth={baseSize.width}
                baseHeight={baseSize.height}
                lazy
                notes={notes}
                inkToolState={inkToolState}
                registerInkRef={registerInkRef}
                onAutoActivatePen={handleAutoActivatePen}
                onHistoryChange={handleHistoryChange}
                onTextSelected={onTextSelected}
                onClickHighlightNote={onClickHighlightNote}
                ocrResult={ocrByPage[idx]}
                showOcrLayer={showOcrLayer}
                showOcrBoxes={showOcrBoxes}
                onScannedDetected={handleScannedDetected}
              />
            ))}
          </div>
        ) : layoutMode === "double" ? (
          <div className="flex min-h-full items-start justify-center gap-4">
            {spreadPages.map((pageIdx) => (
              <PdfPageSurface
                key={pageIdx}
                bookId={bookId}
                pdfDoc={pdfDoc}
                pageNumber={pageIdx + 1}
                scale={effectiveScale}
                baseWidth={baseSize.width}
                baseHeight={baseSize.height}
                notes={notes}
                inkToolState={inkToolState}
                registerInkRef={registerInkRef}
                onAutoActivatePen={handleAutoActivatePen}
                onHistoryChange={handleHistoryChange}
                onTextSelected={onTextSelected}
                onClickHighlightNote={onClickHighlightNote}
                onRenderState={setRendering}
                ocrResult={ocrByPage[pageIdx]}
                showOcrLayer={showOcrLayer}
                showOcrBoxes={showOcrBoxes}
                onScannedDetected={handleScannedDetected}
              />
            ))}
          </div>
        ) : (
          <PdfPageSurface
            bookId={bookId}
            pdfDoc={pdfDoc}
            pageNumber={Math.min(Math.max(currentPage + 1, 1), totalPages)}
            scale={effectiveScale}
            baseWidth={baseSize.width}
            baseHeight={baseSize.height}
            notes={notes}
            inkToolState={inkToolState}
            registerInkRef={registerInkRef}
            onAutoActivatePen={handleAutoActivatePen}
            onHistoryChange={handleHistoryChange}
            onTextSelected={onTextSelected}
            onClickHighlightNote={onClickHighlightNote}
            onRenderState={setRendering}
            ocrResult={ocrByPage[currentPage]}
            showOcrLayer={showOcrLayer}
            showOcrBoxes={showOcrBoxes}
            onScannedDetected={handleScannedDetected}
          />
        )}
      </div>
    </div>
  );
}
