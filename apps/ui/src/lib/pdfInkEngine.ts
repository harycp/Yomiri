import {pdfSurface} from "./pdfRetention";
/**
 * PDF Vector Ink Canvas Engine, Partial Path Eraser, Command-Pattern Undo/Redo,
 * Zoom-Invariant PDF Text Highlight Geometry & Adaptive TextLayer Gap-Bridging.
 *
 * Key engineering invariants:
 * - All ink coordinates are stored normalized in `[0..1]` relative to PDF page dimensions,
 *   guaranteeing resolution independence across zoom levels, DPR, and devices.
 * - Empty overlays release their backing store. A bounded device scale keeps logical coordinates intact.
 * - PDF highlight deduplication sorts rects DESCENDING by width (largest enclosing box first)
 *   so sub-glyph spans never survive over line boxes.
 * - Partial path eraser uses exact point-to-segment distance and slices strokes into clean
 *   sub-strokes; Undo/Redo uses an explicit Command stack (`Add`, `Delete`, `Slice`, `ClearPage`).
 */

import type * as pdfjsLib from "pdfjs-dist";
import type {
  HighlightStyle,
  InkLineStyle,
  InkObject,
  InkShapeKind,
  InkToolKind,
  Note,
  PdfHighlightRange,
} from "./tauri";

export interface PdfViewportRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface ResolvedPdfHighlight {
  note: Note;
  rects: PdfViewportRect[];
  badgePos: { left: number; top: number } | null;
}

export type InkCommand =
  | { type: "add"; item: InkObject }
  | { type: "delete"; item: InkObject; index: number }
  | {
      type: "slice";
      original: InkObject;
      index: number;
      replacements: InkObject[];
    }
  | { type: "clear"; previous: InkObject[] };

export class InkHistoryStack {
  private undoStack: InkCommand[] = [];
  private redoStack: InkCommand[] = [];
  private maxEntries: number;

  constructor(maxEntries = 100) {
    this.maxEntries = maxEntries;
  }

  get canUndo(): boolean {
    return this.undoStack.length > 0;
  }

  get canRedo(): boolean {
    return this.redoStack.length > 0;
  }

  push(cmd: InkCommand): void {
    this.undoStack.push(cmd);
    if (this.undoStack.length > this.maxEntries) {
      this.undoStack.shift();
    }
    this.redoStack = [];
  }

  clear(): void {
    this.undoStack = [];
    this.redoStack = [];
  }

  undo(items: InkObject[]): InkObject[] | null {
    const cmd = this.undoStack.pop();
    if (!cmd) return null;
    this.redoStack.push(cmd);
    const next = [...items];

    switch (cmd.type) {
      case "add": {
        const idx = next.findIndex((it) => it.id === cmd.item.id);
        if (idx >= 0) next.splice(idx, 1);
        return next;
      }
      case "delete": {
        const insertAt = Math.max(0, Math.min(cmd.index, next.length));
        next.splice(insertAt, 0, cmd.item);
        return next;
      }
      case "slice": {
        const repIds = new Set(cmd.replacements.map((r) => r.id));
        const filtered = next.filter((it) => !repIds.has(it.id));
        const insertAt = Math.max(0, Math.min(cmd.index, filtered.length));
        filtered.splice(insertAt, 0, cmd.original);
        return filtered;
      }
      case "clear": {
        return [...cmd.previous];
      }
    }
  }

  redo(items: InkObject[]): InkObject[] | null {
    const cmd = this.redoStack.pop();
    if (!cmd) return null;
    this.undoStack.push(cmd);
    const next = [...items];

    switch (cmd.type) {
      case "add": {
        next.push(cmd.item);
        return next;
      }
      case "delete": {
        const idx = next.findIndex((it) => it.id === cmd.item.id);
        if (idx >= 0) next.splice(idx, 1);
        return next;
      }
      case "slice": {
        const idx = next.findIndex((it) => it.id === cmd.original.id);
        if (idx >= 0) {
          next.splice(idx, 1, ...cmd.replacements);
        }
        return next;
      }
      case "clear": {
        return [];
      }
    }
  }
}

export function applyLineDash(
  ctx: CanvasRenderingContext2D,
  dash: InkLineStyle,
  lineWidthPx: number,
): void {
  const unit = Math.max(2, lineWidthPx);
  if (dash === "dashed") {
    ctx.setLineDash([unit * 3.2, unit * 2]);
  } else if (dash === "dotted") {
    ctx.setLineDash([unit * 0.4, unit * 2]);
  } else {
    ctx.setLineDash([]);
  }
}

function drawSmoothStroke(
  ctx: CanvasRenderingContext2D,
  points: [number, number, number][],
  widthPx: number,
  heightPx: number,
  baseStrokePx: number,
  tool: InkToolKind,
): void {
  if (points.length === 0) return;

  ctx.lineCap = "round";
  ctx.lineJoin = "round";

  if (points.length === 1) {
    const [nx, ny, p] = points[0];
    const radius = Math.max(
      1,
      (baseStrokePx * (tool === "pen" ? 0.65 + p * 0.6 : 1)) / 2,
    );
    ctx.beginPath();
    ctx.arc(nx * widthPx, ny * heightPx, radius, 0, Math.PI * 2);
    ctx.fillStyle = ctx.strokeStyle;
    ctx.fill();
    return;
  }

  // Quadratic midpoint smoothing (Catmull-Rom-like fluid ink curve without overshoot)
  ctx.beginPath();
  const x0 = points[0][0] * widthPx;
  const y0 = points[0][1] * heightPx;
  ctx.moveTo(x0, y0);

  if (points.length === 2) {
    ctx.lineTo(points[1][0] * widthPx, points[1][1] * heightPx);
    ctx.stroke();
    return;
  }

  for (let i = 1; i < points.length - 1; i++) {
    const cx = points[i][0] * widthPx;
    const cy = points[i][1] * heightPx;
    const nx = points[i + 1][0] * widthPx;
    const ny = points[i + 1][1] * heightPx;
    const mx = (cx + nx) / 2;
    const my = (cy + ny) / 2;
    ctx.quadraticCurveTo(cx, cy, mx, my);
  }
  const last = points[points.length - 1];
  ctx.lineTo(last[0] * widthPx, last[1] * heightPx);
  ctx.stroke();
}

function drawShape(
  ctx: CanvasRenderingContext2D,
  shape: InkShapeKind,
  x1: number,
  y1: number,
  x2: number,
  y2: number,
  lineWidthPx: number,
): void {
  const dx = x2 - x1;
  const dy = y2 - y1;
  ctx.beginPath();

  switch (shape) {
    case "rect": {
      ctx.strokeRect(
        Math.min(x1, x2),
        Math.min(y1, y2),
        Math.abs(dx),
        Math.abs(dy),
      );
      return;
    }
    case "circle": {
      const r = Math.hypot(dx, dy) / 2;
      const cx = (x1 + x2) / 2;
      const cy = (y1 + y2) / 2;
      ctx.arc(cx, cy, Math.max(1, r), 0, Math.PI * 2);
      ctx.stroke();
      return;
    }
    case "ellipse": {
      const cx = (x1 + x2) / 2;
      const cy = (y1 + y2) / 2;
      ctx.ellipse(
        cx,
        cy,
        Math.max(1, Math.abs(dx) / 2),
        Math.max(1, Math.abs(dy) / 2),
        0,
        0,
        Math.PI * 2,
      );
      ctx.stroke();
      return;
    }
    case "line": {
      ctx.moveTo(x1, y1);
      ctx.lineTo(x2, y2);
      ctx.stroke();
      return;
    }
    case "arrow": {
      ctx.moveTo(x1, y1);
      ctx.lineTo(x2, y2);
      ctx.stroke();

      const angle = Math.atan2(dy, dx);
      const headLen = Math.max(10, lineWidthPx * 4.2);
      ctx.setLineDash([]);
      ctx.beginPath();
      ctx.moveTo(x2, y2);
      ctx.lineTo(
        x2 - headLen * Math.cos(angle - Math.PI / 6),
        y2 - headLen * Math.sin(angle - Math.PI / 6),
      );
      ctx.moveTo(x2, y2);
      ctx.lineTo(
        x2 - headLen * Math.cos(angle + Math.PI / 6),
        y2 - headLen * Math.sin(angle + Math.PI / 6),
      );
      ctx.stroke();
      return;
    }
  }
}

export function renderInkObjectsToCanvas(
  canvas: HTMLCanvasElement,
  cssWidth: number,
  cssHeight: number,
  items: InkObject[],
  previewItem?: InkObject | null,
): void {
  const size=pdfSurface(cssWidth,cssHeight,window.devicePixelRatio||1,3_000_000);
  if(!size||(!items.length&&!previewItem)){
    if(canvas.width||canvas.height)canvas.width=canvas.height=0;
    return;
  }
  const {width:targetW,height:targetH}=size;

  if (canvas.width !== targetW || canvas.height !== targetH) {
    canvas.width = targetW;
    canvas.height = targetH;
  }

  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  ctx.setTransform(size.x, 0, 0, size.y, 0, 0);
  ctx.clearRect(0, 0, cssWidth, cssHeight);

  const allItems = previewItem ? [...items, previewItem] : items;
  for (const item of allItems) {
    ctx.save();
    if (item.kind === "stroke") {
      const avgPressure =
        item.points.length > 0
          ? item.points.reduce((acc, p) => acc + (p[2] || 0.5), 0) /
            item.points.length
          : 0.5;
      const strokePx = Math.max(
        1,
        item.width_norm *
          cssWidth *
          (item.tool === "pen" ? 0.7 + avgPressure * 0.55 : 1),
      );
      ctx.strokeStyle = item.color;
      ctx.globalAlpha = Math.max(0.05, Math.min(1, item.opacity));
      ctx.lineWidth = strokePx;
      ctx.globalCompositeOperation =
        item.tool === "highlighter" ? "multiply" : "source-over";
      applyLineDash(ctx, item.dash, strokePx);
      drawSmoothStroke(
        ctx,
        item.points,
        cssWidth,
        cssHeight,
        strokePx,
        item.tool,
      );
    } else if (item.kind === "shape") {
      const lineWidthPx = Math.max(1, item.width_norm * cssWidth);
      ctx.strokeStyle = item.color;
      ctx.globalAlpha = Math.max(0.05, Math.min(1, item.opacity));
      ctx.lineWidth = lineWidthPx;
      ctx.lineCap = "round";
      ctx.lineJoin = "round";
      applyLineDash(ctx, item.dash, lineWidthPx);
      drawShape(
        ctx,
        item.shape,
        item.x1 * cssWidth,
        item.y1 * cssHeight,
        item.x2 * cssWidth,
        item.y2 * cssHeight,
        lineWidthPx,
      );
    } else if (item.kind === "free_text") {
      const fontSizePx = Math.max(10, item.font_size_norm * cssWidth);
      ctx.fillStyle = item.color;
      ctx.font = `500 ${fontSizePx}px ${item.font_family || "Inter, sans-serif"}`;
      ctx.textBaseline = "top";
      const lines = item.text.split("\n");
      const lineStep = fontSizePx * 1.3;
      const startX = item.x * cssWidth;
      const startY = item.y * cssHeight;
      lines.forEach((line, idx) => {
        ctx.fillText(line, startX, startY + idx * lineStep);
      });
    }
    ctx.restore();
  }
}

/**
 * Exact point-to-segment distance in pixel space.
 */
function distPointToSegmentPx(
  px: number,
  py: number,
  ax: number,
  ay: number,
  bx: number,
  by: number,
): number {
  const dx = bx - ax;
  const dy = by - ay;
  const lenSq = dx * dx + dy * dy;
  if (lenSq <= 1e-6) return Math.hypot(px - ax, py - ay);
  let t = ((px - ax) * dx + (py - ay) * dy) / lenSq;
  t = Math.max(0, Math.min(1, t));
  const projX = ax + t * dx;
  const projY = ay + t * dy;
  return Math.hypot(px - projX, py - projY);
}

/**
 * Erases at pixel coordinate `(px, py)` with radius `radiusPx`.
 * - `mode === "stroke"`: removes any touched stroke/shape/text atomically.
 * - `mode === "partial"`: slices touched strokes into sub-strokes outside the eraser circle,
 *   and removes touched shapes/free_text items cleanly.
 */
export function eraseInkAtPoint(
  items: InkObject[],
  px: number,
  py: number,
  radiusPx: number,
  cssWidth: number,
  cssHeight: number,
  mode: "partial" | "stroke",
): { nextItems: InkObject[]; commands: InkCommand[] } | null {
  const nextItems: InkObject[] = [];
  const commands: InkCommand[] = [];
  let changed = false;

  for (let idx = 0; idx < items.length; idx++) {
    const item = items[idx];

    if (item.kind === "stroke") {
      const hitThreshold =
        radiusPx + Math.max(2, (item.width_norm * cssWidth) / 2);

      if (mode === "stroke") {
        let hit = false;
        if (item.points.length === 1) {
          const [nx, ny] = item.points[0];
          hit = Math.hypot(px - nx * cssWidth, py - ny * cssHeight) <= hitThreshold;
        } else {
          for (let i = 0; i < item.points.length - 1; i++) {
            const [ax, ay] = item.points[i];
            const [bx, by] = item.points[i + 1];
            if (
              distPointToSegmentPx(
                px,
                py,
                ax * cssWidth,
                ay * cssHeight,
                bx * cssWidth,
                by * cssHeight,
              ) <= hitThreshold
            ) {
              hit = true;
              break;
            }
          }
        }
        if (hit) {
          changed = true;
          commands.push({ type: "delete", item, index: idx });
        } else {
          nextItems.push(item);
        }
      } else {
        // Partial path slicing
        const keptChunks: [number, number, number][][] = [];
        let currentChunk: [number, number, number][] = [];
        let anyRemoved = false;

        for (let i = 0; i < item.points.length; i++) {
          const pt = item.points[i];
          const ptDist = Math.hypot(
            px - pt[0] * cssWidth,
            py - pt[1] * cssHeight,
          );
          let segHit = ptDist <= hitThreshold;
          if (!segHit && i > 0) {
            const prev = item.points[i - 1];
            segHit =
              distPointToSegmentPx(
                px,
                py,
                prev[0] * cssWidth,
                prev[1] * cssHeight,
                pt[0] * cssWidth,
                pt[1] * cssHeight,
              ) <= hitThreshold;
          }

          if (segHit) {
            anyRemoved = true;
            if (currentChunk.length >= 2) {
              keptChunks.push(currentChunk);
            }
            currentChunk = [];
          } else {
            currentChunk.push(pt);
          }
        }
        if (currentChunk.length >= 2) {
          keptChunks.push(currentChunk);
        }

        if (!anyRemoved) {
          nextItems.push(item);
        } else {
          changed = true;
          const replacements: InkObject[] = keptChunks.map((pts) => ({
            ...item,
            id: crypto.randomUUID(),
            points: pts,
          }));
          if (replacements.length === 0) {
            commands.push({ type: "delete", item, index: idx });
          } else {
            commands.push({
              type: "slice",
              original: item,
              index: idx,
              replacements,
            });
            nextItems.push(...replacements);
          }
        }
      }
      continue;
    }

    if (item.kind === "shape") {
      const x1 = item.x1 * cssWidth;
      const y1 = item.y1 * cssHeight;
      const x2 = item.x2 * cssWidth;
      const y2 = item.y2 * cssHeight;
      const minX = Math.min(x1, x2) - radiusPx;
      const maxX = Math.max(x1, x2) + radiusPx;
      const minY = Math.min(y1, y2) - radiusPx;
      const maxY = Math.max(y1, y2) + radiusPx;
      const hit = px >= minX && px <= maxX && py >= minY && py <= maxY;
      if (hit) {
        changed = true;
        commands.push({ type: "delete", item, index: idx });
      } else {
        nextItems.push(item);
      }
      continue;
    }

    if (item.kind === "free_text") {
      const fontSize = Math.max(10, item.font_size_norm * cssWidth);
      const tx = item.x * cssWidth;
      const ty = item.y * cssHeight;
      const lines = item.text.split("\n");
      const maxChars = Math.max(...lines.map((l) => l.length), 1);
      const estW = maxChars * fontSize * 0.62;
      const estH = lines.length * fontSize * 1.35;
      const hit =
        px >= tx - radiusPx &&
        px <= tx + estW + radiusPx &&
        py >= ty - radiusPx &&
        py <= ty + estH + radiusPx;
      if (hit) {
        changed = true;
        commands.push({ type: "delete", item, index: idx });
      } else {
        nextItems.push(item);
      }
    }
  }

  return changed ? { nextItems, commands } : null;
}

/**
 * Captures a zoom-invariant `PdfHighlightRange` (in native PDF user-space points)
 * from a DOM `Range` inside a PDF page's `.hr-pdf-text-layer`.
 */
export function capturePdfHighlightRange(
  range: Range,
  pageIndex: number,
  pageWrapper: HTMLElement,
  viewport: pdfjsLib.PageViewport,
): PdfHighlightRange | null {
  const wrapperRect = pageWrapper.getBoundingClientRect();
  const rawRects = Array.from(range.getClientRects()).filter(
    (r) => r.width > 1 && r.height > 1,
  );
  if (rawRects.length === 0) return null;

  // Convert client rects to page-local CSS rects, then merge same-line fragments
  const localRects: PdfViewportRect[] = rawRects
    .map((r) => ({
      left: Math.max(0, r.left - wrapperRect.left),
      top: Math.max(0, r.top - wrapperRect.top),
      width: Math.min(wrapperRect.width, r.width),
      height: Math.min(wrapperRect.height, r.height),
    }))
    .filter((r) => r.width > 0.5 && r.height > 0.5);

  const merged = deduplicateAndMergePdfRects(localRects);
  const coords: [number, number, number, number][] = merged.map((r) => {
    const p1 = viewport.convertToPdfPoint(r.left, r.top);
    const p2 = viewport.convertToPdfPoint(r.left + r.width, r.top + r.height);
    return [
      Number(Math.min(p1[0], p2[0]).toFixed(2)),
      Number(Math.min(p1[1], p2[1]).toFixed(2)),
      Number(Math.max(p1[0], p2[0]).toFixed(2)),
      Number(Math.max(p1[1], p2[1]).toFixed(2)),
    ];
  });

  if (coords.length === 0) return null;
  return { page: pageIndex, coords };
}

/**
 * Deduplicates overlapping PDF highlight rects cleanly:
 * - Sorts **DESCENDING by width** so wider line boxes swallow sub-glyph boxes (fixing ascending-sort bug).
 * - Merges adjacent rects on the same visual line.
 */
export function deduplicateAndMergePdfRects(
  rects: PdfViewportRect[],
): PdfViewportRect[] {
  if (rects.length <= 1) return rects;

  // Step 1: Drop rects strictly contained inside a wider rect (sort DESCENDING by width!)
  const byWidthDesc = [...rects].sort((a, b) => b.width - a.width);
  const filtered: PdfViewportRect[] = [];

  for (const r of byWidthDesc) {
    const isContained = filtered.some(
      (kept) =>
        r.left >= kept.left - 1.5 &&
        r.left + r.width <= kept.left + kept.width + 1.5 &&
        r.top >= kept.top - 1.5 &&
        r.top + r.height <= kept.top + kept.height + 1.5,
    );
    if (!isContained) {
      filtered.push(r);
    }
  }

  // Step 2: Sort top-to-bottom, left-to-right and merge same-line boxes
  filtered.sort((a, b) =>
    Math.abs(a.top - b.top) <= 4 ? a.left - b.left : a.top - b.top,
  );

  const merged: PdfViewportRect[] = [];
  for (const r of filtered) {
    const last = merged[merged.length - 1];
    if (
      last &&
      Math.abs(last.top - r.top) <= Math.max(4, Math.min(last.height, r.height) * 0.45) &&
      r.left <= last.left + last.width + 6
    ) {
      const newLeft = Math.min(last.left, r.left);
      const newTop = Math.min(last.top, r.top);
      const newRight = Math.max(last.left + last.width, r.left + r.width);
      const newBottom = Math.max(last.top + last.height, r.top + r.height);
      last.left = newLeft;
      last.top = newTop;
      last.width = newRight - newLeft;
      last.height = newBottom - newTop;
    } else {
      merged.push({ ...r });
    }
  }

  return merged;
}

/**
 * Projects stored `PdfHighlightRange` notes for `pageIndex` into exact viewport CSS rectangles.
 */
export function projectPdfPageHighlights(
  notes: Note[],
  pageIndex: number,
  viewport: pdfjsLib.PageViewport,
): ResolvedPdfHighlight[] {
  const results: ResolvedPdfHighlight[] = [];
  for (const note of notes) {
    if (note.content_format === "ink_svg") continue;
    let parsed: PdfHighlightRange | null = null;
    try {
      const obj = JSON.parse(note.range_json) as Partial<PdfHighlightRange>;
      if (typeof obj.page === "number" && Array.isArray(obj.coords)) {
        parsed = obj as PdfHighlightRange;
      }
    } catch {
      parsed = null;
    }
    if (!parsed || parsed.page !== pageIndex) continue;

    const rawRects: PdfViewportRect[] = [];
    for (const box of parsed.coords) {
      if (!Array.isArray(box) || box.length !== 4) continue;
      const [x1, y1] = viewport.convertToViewportPoint(box[0], box[1]);
      const [x2, y2] = viewport.convertToViewportPoint(box[2], box[3]);
      const left = Math.min(x1, x2);
      const top = Math.min(y1, y2);
      const width = Math.abs(x2 - x1);
      const height = Math.abs(y2 - y1);
      if (width > 1 && height > 1) {
        rawRects.push({ left, top, width, height });
      }
    }

    const rects = deduplicateAndMergePdfRects(rawRects);
    if (rects.length === 0) continue;

    const first = rects[0];
    results.push({
      note,
      rects,
      badgePos:
        note.note_content.trim().length > 0
          ? { left: Math.max(2, first.left - 8), top: Math.max(2, first.top - 8) }
          : null,
    });
  }
  return results;
}

export function getPdfHighlightBoxStyle(
  style: HighlightStyle,
  colorHex: string,
): React.CSSProperties {
  if (style === "background") {
    return {
      backgroundColor: colorHex,
      opacity: 0.36,
      mixBlendMode: "multiply",
      borderRadius: "2px",
    };
  }
  if (style === "underline") {
    return {
      borderBottom: `2px solid ${colorHex}`,
      backgroundColor: "transparent",
    };
  }
  if (style === "strikethrough") {
    return {
      backgroundImage: `linear-gradient(to bottom, transparent 46%, ${colorHex} 46%, ${colorHex} 56%, transparent 56%)`,
    };
  }
  // wavy
  return {
    borderBottom: `2px wavy ${colorHex}`,
    backgroundColor: "transparent",
  };
}

/**
 * Adaptive TextLayer line-height gap-bridging (applies on ALL OSes).
 * Slightly widens vertical hit-boxes of text spans where lines are separated by
 * inter-line gaps so dragging a selection smoothly bridges line breaks without flickering.
 */
export function applyAdaptiveTextLayerGapBridging(
  textLayer: HTMLElement,
): void {
  const spans = Array.from(textLayer.querySelectorAll<HTMLSpanElement>("span"));
  if (spans.length < 2) return;

  const lines: { top: number; bottom: number; spans: HTMLSpanElement[] }[] = [];
  for (const span of spans) {
    if (!span.textContent || span.getAttribute("role") === "img") continue;
    const top = Number.parseFloat(span.style.top || "0");
    const height = span.offsetHeight || 12;
    if (!Number.isFinite(top)) continue;
    const existing = lines.find((l) => Math.abs(l.top - top) < 3);
    if (existing) {
      existing.spans.push(span);
      existing.bottom = Math.max(existing.bottom, top + height);
    } else {
      lines.push({ top, bottom: top + height, spans: [span] });
    }
  }

  lines.sort((a, b) => a.top - b.top);
  for (let i = 0; i < lines.length - 1; i++) {
    const gap = lines[i + 1].top - lines[i].bottom;
    if (gap > 1 && gap < 18) {
      for (const span of lines[i].spans) {
        const h = span.offsetHeight;
        if (h > 0) {
          const factor = Math.min(1.65, (h + gap * 0.85) / h);
          span.style.lineHeight = factor.toFixed(2);
        }
      }
    }
  }
}
