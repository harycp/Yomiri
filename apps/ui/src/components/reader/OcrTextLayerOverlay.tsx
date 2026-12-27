import { tr } from "../../lib/i18n";
import { useMemo } from "react";
import type { FixedTextSpan, OcrPageResult } from "../../lib/tauri";

interface OcrTextLayerOverlayProps {
  /** Cached offline OCR page result (for scanned PDFs, Comics, or DjVu). */
  ocrResult?: OcrPageResult | null;
  /** Native fixed-layout hidden text spans (e.g. DjVu TXTa/TXTz zones). */
  nativeSpans?: FixedTextSpan[] | null;
  /** Rendered surface dimensions in CSS pixels. */
  widthPx: number;
  heightPx: number;
  /** Optional debug outline toggle for verifying alignment. */
  showBoxes?: boolean;
  className?: string;
}

interface RenderSpan {
  key: string;
  text: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

/**
 * Transparent, natively selectable text layer positioned identically over scanned PDFs,
 * Comics, and DjVu pages. Uses `.hr-pdf-text-layer` styling so text selection, copy, and
 * `capturePdfHighlightRange` work identically to native digital PDFs.
 */
export function OcrTextLayerOverlay({
  ocrResult,
  nativeSpans,
  widthPx,
  heightPx,
  showBoxes = false,
  className = "",
}: OcrTextLayerOverlayProps) {
  const spans = useMemo<RenderSpan[]>(() => {
    if (ocrResult && ocrResult.lines.length > 0) {
      const out: RenderSpan[] = [];
      ocrResult.lines.forEach((line, li) => {
        if (line.words.length > 0) {
          line.words.forEach((word, wi) => {
            if (!word.text.trim()) return;
            const suffix = wi < line.words.length - 1 ? " " : "";
            out.push({
              key: `ocr-${li}-${wi}`,
              text: `${word.text}${suffix}`,
              x: word.x,
              y: word.y,
              w: Math.max(word.w, 0.008),
              h: Math.max(word.h, 0.01),
            });
          });
        } else if (line.text.trim()) {
          out.push({
            key: `ocr-l-${li}`,
            text: line.text,
            x: line.x,
            y: line.y,
            w: Math.max(line.w, 0.02),
            h: Math.max(line.h, 0.012),
          });
        }
      });
      return out;
    }

    if (nativeSpans && nativeSpans.length > 0) {
      return nativeSpans
        .filter((s) => s.text.trim().length > 0 && s.w > 0 && s.h > 0)
        .map((s, idx) => ({
          key: `nat-${idx}`,
          text: `${s.text} `,
          x: s.x,
          y: s.y,
          w: s.w,
          h: s.h,
        }));
    }

    return [];
  }, [nativeSpans, ocrResult]);

  if (spans.length === 0 || widthPx <= 0 || heightPx <= 0) {
    return null;
  }

  return (
    <div
      className={`hr-pdf-text-layer absolute inset-0 overflow-hidden select-text ${className}`}
      style={{ zIndex: 3, pointerEvents: "auto" }}
      aria-label={tr("Lapisan teks")}
    >
      {spans.map((span) => {
        const boxH = Math.max(8, span.h * heightPx);
        const fontSize = Math.max(7, Math.round(boxH * 0.84));
        return (
          <span
            key={span.key}
            style={{
              position: "absolute",
              left: `${span.x * 100}%`,
              top: `${span.y * 100}%`,
              width: `${span.w * 100}%`,
              height: `${span.h * 100}%`,
              fontSize: `${fontSize}px`,
              lineHeight: `${boxH}px`,
              color: "transparent",
              whiteSpace: "pre",
              overflow: "hidden",
              cursor: "text",
              borderRadius: showBoxes ? "2px" : undefined,
              outline: showBoxes
                ? "1px solid color-mix(in srgb, var(--hr-amber) 45%, transparent)"
                : undefined,
            }}
          >
            {span.text}
          </span>
        );
      })}
    </div>
  );
}
