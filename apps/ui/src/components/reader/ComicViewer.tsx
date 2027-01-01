import { usePageSwipe } from "../../lib/usePageSwipe";
import { tr } from "../../lib/i18n";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowLeftRight,
  BookOpen,
  Columns2,
  FileText,
  Maximize2,
  MoveHorizontal,
  ScrollText,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import {
  type OcrPageResult,
  buildYomiriUrl,
  getOcrPage,
  ocrBookPage,
} from "../../lib/tauri";
import { OcrPopoverControl } from "./OcrPopoverControl";
import { OcrTextLayerOverlay } from "./OcrTextLayerOverlay";

interface ComicViewerProps {
  motion?: import("../../lib/readerProfiles").Motion;
  allowSwipe?:boolean;

  bookId: string;
  protocolOrigin: string;
  totalPages: number;
  currentPage: number;
  onChangePage: (page: number) => void;
  onStatus?: (msg: string) => void;
}

type ComicLayout = "single" | "double" | "webtoon";
type ComicFit = "height" | "width" | "custom";

function computeSpreadPages(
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

interface ComicImageWithOcrProps {
  src: string;
  alt: string;
  style: React.CSSProperties;
  className?: string;
  loading?: "lazy" | "eager";
  ocrResult?: OcrPageResult | null;
  showTextLayer: boolean;
  showBoxes: boolean;
  onClick?: (e: React.MouseEvent<HTMLImageElement>) => void;
}

function ComicImageWithOcr({
  src,
  alt,
  style,
  className = "",
  loading,
  ocrResult,
  showTextLayer,
  showBoxes,
  onClick,
}: ComicImageWithOcrProps) {
  const imgRef = useRef<HTMLImageElement | null>(null);
  const [dims, setDims] = useState({ w: 0, h: 0 });

  const measure = useCallback(() => {
    const el = imgRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    if (rect.width > 0 && rect.height > 0) {
      setDims({ w: Math.round(rect.width), h: Math.round(rect.height) });
    }
  }, []);

  useEffect(() => {
    const el = imgRef.current;
    if (!el) return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [measure]);

  const handleImageClick = useCallback(
    (e: React.MouseEvent<HTMLImageElement>) => {
      const sel = window.getSelection()?.toString() ?? "";
      if (sel.trim().length > 0) return;
      onClick?.(e);
    },
    [onClick],
  );

  return (
    <div className="relative inline-flex max-w-full items-center justify-center">
      <img
        ref={imgRef}
        src={src}
        alt={alt}
        loading={loading}
        onLoad={measure}
        onClick={handleImageClick}
        style={style}
        className={className}
        draggable={false}
      />
      {showTextLayer && ocrResult && dims.w > 0 && dims.h > 0 && (
        <OcrTextLayerOverlay
          ocrResult={ocrResult}
          widthPx={dims.w}
          heightPx={dims.h}
          showBoxes={showBoxes}
        />
      )}
    </div>
  );
}

export function ComicViewer({
  motion,
  allowSwipe=true,
  bookId,
  protocolOrigin,
  totalPages,
  currentPage,
  onChangePage,
  onStatus,
}: ComicViewerProps) {
  const [layout, setLayout] = useState<ComicLayout>("single");
  const [fitMode, setFitMode] = useState<ComicFit>("height");
  const [zoomPct, setZoomPct] = useState<number>(100);
  const [startFromEven, setStartFromEven] = useState<boolean>(true);
  const [mangaRtl, setMangaRtl] = useState<boolean>(false);
  const [ocrByPage, setOcrByPage] = useState<
    Record<number, OcrPageResult | null>
  >({});
  const [showTextLayer, setShowTextLayer] = useState<boolean>(true);
  const [showOcrBoxes, setShowOcrBoxes] = useState<boolean>(false);

  useEffect(() => {
    setOcrByPage({});
  }, [bookId]);

  const pageUrl = useCallback(
    (idx: number) =>
      buildYomiriUrl(protocolOrigin, `book/${bookId}/page/${idx}`),
    [bookId, protocolOrigin],
  );

  const spreadPages = useMemo(
    () => computeSpreadPages(currentPage, totalPages, startFromEven),
    [currentPage, totalPages, startFromEven],
  );

  // Load cached OCR for currently visible page(s)
  useEffect(() => {
    const targets = layout === "double" ? spreadPages : [currentPage];
    let cancelled = false;
    for (const pIdx of targets) {
      if (pIdx < 0 || pIdx >= totalPages || ocrByPage[pIdx] !== undefined) {
        continue;
      }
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
  }, [bookId, currentPage, layout, ocrByPage, spreadPages, totalPages]);

  const handleRecognizeComicPage = useCallback(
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

  const stepPage = useCallback(
    (delta: 1 | -1) => {
      if (layout === "double") {
        const curSpread = computeSpreadPages(
          currentPage,
          totalPages,
          startFromEven,
        );
        if (curSpread.length === 0) return;
        if (delta > 0) {
          const next = curSpread[curSpread.length - 1] + 1;
          if (next < totalPages) onChangePage(next);
        } else {
          const prev = curSpread[0] - 1;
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
    enabled: allowSwipe &&  layout !== "webtoon" && fitMode !== "custom",
    pageKey: bookId + ":" + currentPage + ":" + layout,
    rtl: mangaRtl,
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
        stepPage(mangaRtl ? -1 : 1);
      } else if (e.key === "ArrowLeft" || e.key === "PageUp") {
        e.preventDefault();
        e.stopPropagation();
        stepPage(mangaRtl ? 1 : -1);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [mangaRtl, stepPage]);

  const singleImgStyle: React.CSSProperties =
    fitMode === "width"
      ? { width: "100%", maxWidth: "1080px", height: "auto" }
      : fitMode === "height"
        ? { maxHeight: "calc(100vh - 168px)", maxWidth: "100%" }
        : {
            maxHeight: `${Math.round(zoomPct * 0.84)}vh`,
            maxWidth: `${zoomPct}%`,
          };

  const spreadImgStyle: React.CSSProperties =
    fitMode === "width"
      ? { width: "100%", height: "auto" }
      : fitMode === "height"
        ? { maxHeight: "calc(100vh - 168px)", maxWidth: "100%" }
        : {
            maxHeight: `${Math.round(zoomPct * 0.84)}vh`,
            maxWidth: "100%",
          };

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      <div
        className="hr-no-scrollbar flex h-11 shrink-0 items-center justify-between gap-2 overflow-x-auto border-b px-3 text-xs sm:px-4"
        style={{
          backgroundColor: "var(--hr-surface)",
          borderColor: "var(--hr-border-subtle)",
        }}
      >
        <div className="flex shrink-0 items-center gap-2">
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
                  id: "webtoon",
                  label: tr("Gulir"),
                  icon: <ScrollText className="h-3.5 w-3.5" />,
                },
              ] as { id: ComicLayout; label: string; icon: React.ReactNode }[]
            ).map((mode) => (
              <button
                key={mode.id}
                type="button"
                onClick={() => setLayout(mode.id)}
                className="hr-segment-btn"
                data-active={layout === mode.id}
                style={{ height: 26 }}
              >
                {mode.icon}
                <span>{mode.label}</span>
              </button>
            ))}
          </div>

          {layout === "double" && (
            <button
              type="button"
              onClick={() => setStartFromEven((v) => !v)}
              title={tr("Mulai dari halaman genap (sampul tampil sendiri)")}
              className="hr-btn-ghost"
              data-active={startFromEven}
            >
              <BookOpen className="h-3.5 w-3.5" />
              <span>{tr("Sampul solo")}</span>
            </button>
          )}

          {layout !== "webtoon" && (
            <button
              type="button"
              onClick={() => setMangaRtl((v) => !v)}
              title={tr("Arah baca kanan ke kiri (Manga)")}
              className="hr-btn-ghost"
              data-active={mangaRtl}
            >
              <ArrowLeftRight className="h-3.5 w-3.5" />
              <span>{mangaRtl ? tr("Kanan → Kiri") : tr("Kiri → Kanan")}</span>
            </button>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          <OcrPopoverControl key={bookId}
            bookId={bookId}
            currentPage={currentPage}
            totalPages={totalPages}
            currentPageOcr={ocrByPage[currentPage] ?? null}
            showTextLayer={showTextLayer}
            onToggleTextLayer={setShowTextLayer}
            showBoxes={showOcrBoxes}
            onToggleBoxes={setShowOcrBoxes}
            onRecognizePage={handleRecognizeComicPage}
            onCorrected={page => setOcrByPage(prev=>({...prev,[page.pageIndex]:page}))}
              onCacheCleared={() => setOcrByPage({})}
            onStatus={onStatus}
          />

          <button
            type="button"
            onClick={() => setFitMode("height")}
            title={tr("Sesuai tinggi layar")}
            className="hr-btn-ghost"
            data-active={fitMode === "height"}
          >
            <Maximize2 className="h-3.5 w-3.5" />
            <span>{tr("Tinggi")}</span>
          </button>

          <button
            type="button"
            onClick={() => setFitMode("width")}
            title={tr("Sesuai lebar layar")}
            className="hr-btn-ghost"
            data-active={fitMode === "width"}
          >
            <MoveHorizontal className="h-3.5 w-3.5" />
            <span>{tr("Lebar")}</span>
          </button>

          <button
            type="button"
            onClick={() => {
              setFitMode("custom");
              setZoomPct((z) => Math.max(40, z - 15));
            }}
            className="hr-icon-btn"
            style={{ width: 28, height: 28 }}
          >
            <ZoomOut className="h-3.5 w-3.5" />
          </button>
          <span className="w-11 text-center text-xs tabular-nums">
            {fitMode === "custom"
              ? `${zoomPct}%`
              : fitMode === "width"
                ? tr("Lebar")
                : tr("Tinggi")}
          </span>
          <button
            type="button"
            onClick={() => {
              setFitMode("custom");
              setZoomPct((z) => Math.min(220, z + 15));
            }}
            className="hr-icon-btn"
            style={{ width: 28, height: 28 }}
          >
            <ZoomIn className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <div {...pageSwipe} className="flex-1 overflow-auto p-5">
        {layout === "webtoon" ? (
          <div className="mx-auto flex max-w-4xl flex-col items-center gap-3">
            {Array.from({ length: totalPages }, (_, idx) => (
              <ComicImageWithOcr
                key={idx}
                src={pageUrl(idx)}
                alt={tr("Halaman {0}", idx + 1)}
                loading="lazy"
                ocrResult={ocrByPage[idx]}
                showTextLayer={showTextLayer}
                showBoxes={showOcrBoxes}
                onClick={() => onChangePage(idx)}
                style={{
                  width: fitMode === "custom" ? `${zoomPct}%` : "100%",
                  maxWidth: "100%",
                }}
                className="rounded-lg shadow-md"
              />
            ))}
          </div>
        ) : layout === "double" ? (
          <div
            className={`flex min-h-full items-center justify-center gap-3 ${
              mangaRtl ? "flex-row-reverse" : "flex-row"
            }`}
          >
            {spreadPages.map((pageIdx) => (
              <div key={pageIdx} className="max-w-[49%]">
                <ComicImageWithOcr
                  src={pageUrl(pageIdx)}
                  alt={tr("Halaman {0}", pageIdx + 1)}
                  ocrResult={ocrByPage[pageIdx]}
                  showTextLayer={showTextLayer}
                  showBoxes={showOcrBoxes}
                  onClick={() => {
                    const isFirst = pageIdx === spreadPages[0];
                    stepPage(isFirst ? -1 : 1);
                  }}
                  style={spreadImgStyle}
                  className="cursor-pointer rounded-lg object-contain shadow-lg"
                />
              </div>
            ))}
          </div>
        ) : (
          <div className="flex min-h-full items-center justify-center">
            <ComicImageWithOcr
              src={pageUrl(currentPage)}
              alt={tr("Halaman {0}", currentPage + 1)}
              ocrResult={ocrByPage[currentPage]}
              showTextLayer={showTextLayer}
              showBoxes={showOcrBoxes}
              onClick={(e) => {
                const rect = e.currentTarget.getBoundingClientRect();
                const clickedLeft = e.clientX - rect.left < rect.width / 2;
                stepPage(clickedLeft ? (mangaRtl ? 1 : -1) : mangaRtl ? -1 : 1);
              }}
              style={singleImgStyle}
              className="cursor-pointer rounded-lg object-contain shadow-lg"
            />
          </div>
        )}
      </div>
    </div>
  );
}
