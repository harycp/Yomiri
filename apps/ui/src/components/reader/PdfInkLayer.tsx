import { inkWrites } from "../../store/useYomiriStore";
import { tr } from "../../lib/i18n";
import {
  forwardRef,
  useCallback,
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
} from "react";
import {
  InkHistoryStack,
  eraseInkAtPoint,
  renderInkObjectsToCanvas,
} from "../../lib/pdfInkEngine";
import { type InkObject, getPdfInkPage } from "../../lib/tauri";
import type { PdfInkToolState } from "./PdfInkToolbar";

export interface PdfInkLayerHandle {
  undo: () => void;
  redo: () => void;
  clearPage: () => void;
}

interface PdfInkLayerProps {
  bookId: string;
  pageIndex: number; // 0-based
  widthPx: number;
  heightPx: number;
  toolState: PdfInkToolState;
  onAutoActivatePen?: () => void;
  onHistoryChange?: (canUndo: boolean, canRedo: boolean) => void;
}

interface PendingTextBox {
  x: number;
  y: number;
  value: string;
}

export const PdfInkLayer = forwardRef<PdfInkLayerHandle, PdfInkLayerProps>(
  function PdfInkLayer(
    {
      bookId,
      pageIndex,
      widthPx,
      heightPx,
      toolState,
      onAutoActivatePen,
      onHistoryChange,
    },
    ref,
  ) {
    const canvasRef = useRef<HTMLCanvasElement | null>(null);
    const itemsRef = useRef<InkObject[]>([]);
    const previewRef = useRef<InkObject | null>(null);
    const historyRef = useRef<InkHistoryStack>(new InkHistoryStack(100));
    const activePointerRef = useRef<number | null>(null);
    const ready = useRef(false);
    const textDraft = useRef<InkObject | null>(null);
    const [failure, setFailure] = useState(false);
    const [retry, setRetry] = useState(0);

    const [itemsVersion, setItemsVersion] = useState(0);
    const [pendingText, setPendingText] = useState<PendingTextBox | null>(null);

    const notifyHistory = useCallback(() => {
      onHistoryChange?.(historyRef.current.canUndo, historyRef.current.canRedo);
    }, [onHistoryChange]);

    const scheduleSave = useCallback(
      (items: InkObject[]) => {
        if (ready.current) inkWrites.schedule(bookId, pageIndex, items);
      },
      [bookId, pageIndex],
    );

    const redraw = useCallback(() => {
      const canvas = canvasRef.current;
      if (!canvas) return;
      renderInkObjectsToCanvas(
        canvas,
        widthPx,
        heightPx,
        itemsRef.current,
        previewRef.current,
      );
    }, [widthPx, heightPx]);

    // Load persisted ink vector objects for this page
    useEffect(() => {
      let cancelled = false;
      historyRef.current.clear();
      notifyHistory();
      setPendingText(null);

      ready.current = false;
      textDraft.current = null;
      setFailure(false);
      itemsRef.current = [];
      previewRef.current = null;
      activePointerRef.current = null;
      const canvas = canvasRef.current;
      if (canvas) canvas.width = canvas.height = 0;
      void inkWrites
        .flush(bookId, pageIndex)
        .then(async (pending) => {
          if (cancelled) return;
          const page = pending ?? (await getPdfInkPage(bookId, pageIndex));
          if (cancelled) return;
          itemsRef.current = page.items ?? [];
          ready.current = true;
          setItemsVersion((v) => v + 1);
        })
        .catch(() => {
          if (!cancelled) setFailure(true);
        });
      // Removing a focused textarea does not always dispatch blur. Commit
      // outstanding input once before shutdown or virtual page eviction.
      const finishEdit = (mounted: boolean) => {
        const item = textDraft.current ?? previewRef.current;
        if (!ready.current || !item) return;
        textDraft.current = null;
        previewRef.current = null;
        activePointerRef.current = null;
        itemsRef.current = [...itemsRef.current, item];
        inkWrites.schedule(bookId, pageIndex, itemsRef.current);
        if (mounted) {
          historyRef.current.push({ type: "add", item });
          setPendingText(null);
          setItemsVersion((v) => v + 1);
          notifyHistory();
        }
      };
      const unregister = inkWrites.onFlush(() => finishEdit(true));
      return () => {
        cancelled = true;
        unregister();
        finishEdit(false);
        ready.current = false;
        void inkWrites.flush(bookId, pageIndex);
        if (canvas) canvas.width = canvas.height = 0;
      };
    }, [bookId, pageIndex, notifyHistory, retry]);

    // Re-render at crisp DPR whenever size or items change
    useEffect(() => {
      redraw();
    }, [redraw, itemsVersion]);

    useImperativeHandle(
      ref,
      () => ({
        undo: () => {
          const next = historyRef.current.undo(itemsRef.current);
          if (!next) return;
          itemsRef.current = next;
          redraw();
          notifyHistory();
          scheduleSave(next);
        },
        redo: () => {
          const next = historyRef.current.redo(itemsRef.current);
          if (!next) return;
          itemsRef.current = next;
          redraw();
          notifyHistory();
          scheduleSave(next);
        },
        clearPage: () => {
          if (itemsRef.current.length === 0) return;
          historyRef.current.push({
            type: "clear",
            previous: [...itemsRef.current],
          });
          itemsRef.current = [];
          previewRef.current = null;
          redraw();
          notifyHistory();
          scheduleSave([]);
        },
      }),
      [bookId, notifyHistory, pageIndex, redraw, scheduleSave],
    );

    const toLocalCoords = (e: PointerEvent | React.PointerEvent) => {
      const canvas = canvasRef.current;
      if (!canvas) return { px: 0, py: 0, nx: 0, ny: 0 };
      const rect = canvas.getBoundingClientRect();
      const px = Math.max(0, Math.min(widthPx, e.clientX - rect.left));
      const py = Math.max(0, Math.min(heightPx, e.clientY - rect.top));
      return {
        px,
        py,
        nx: Number((px / Math.max(widthPx, 1)).toFixed(5)),
        ny: Number((py / Math.max(heightPx, 1)).toFixed(5)),
      };
    };

    const handlePointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
      if (!ready.current || activePointerRef.current !== null) return;
      // Stylus auto-switch: if user touches with Apple Pencil / Surface Pen, auto-enter Pen mode!
      if (toolState.tool === "read") {
        if (e.pointerType === "pen") {
          onAutoActivatePen?.();
        }
        return;
      }
      if (e.button !== 0 && e.pointerType === "mouse") return;

      e.preventDefault();
      e.stopPropagation();

      const { px, py, nx, ny } = toLocalCoords(e);

      if (toolState.tool === "text") {
        setPendingText({ x: px, y: py, value: "" });
        return;
      }

      activePointerRef.current = e.pointerId;
      e.currentTarget.setPointerCapture(e.pointerId);

      if (
        toolState.tool === "eraser_partial" ||
        toolState.tool === "eraser_stroke"
      ) {
        const res = eraseInkAtPoint(
          itemsRef.current,
          px,
          py,
          Math.max(6, toolState.widthPx * 1.4),
          widthPx,
          heightPx,
          toolState.tool === "eraser_partial" ? "partial" : "stroke",
        );
        if (res) {
          for (const cmd of res.commands) historyRef.current.push(cmd);
          itemsRef.current = res.nextItems;
          redraw();
          notifyHistory();
          scheduleSave(res.nextItems);
        }
        return;
      }

      const pressure = e.pressure > 0 ? Number(e.pressure.toFixed(3)) : 0.5;
      const widthNorm = Number(
        (toolState.widthPx / Math.max(widthPx, 1)).toFixed(5),
      );

      if (toolState.tool === "pen" || toolState.tool === "highlighter") {
        previewRef.current = {
          kind: "stroke",
          id: crypto.randomUUID(),
          tool: toolState.tool,
          color: toolState.color,
          opacity: toolState.opacity,
          width_norm: widthNorm,
          dash: toolState.tool === "pen" ? toolState.lineStyle : "solid",
          points: [[nx, ny, pressure]],
        };
        redraw();
      } else if (toolState.tool === "shape") {
        previewRef.current = {
          kind: "shape",
          id: crypto.randomUUID(),
          shape: toolState.shape,
          color: toolState.color,
          opacity: toolState.opacity,
          width_norm: widthNorm,
          dash: toolState.lineStyle,
          x1: nx,
          y1: ny,
          x2: nx,
          y2: ny,
        };
        redraw();
      }
    };

    const handlePointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
      if (activePointerRef.current !== e.pointerId) return;
      e.preventDefault();

      // Use high-frequency coalesced events when available for buttery stylus ink
      const nativeEv = e.nativeEvent;
      const samples: PointerEvent[] =
        typeof nativeEv.getCoalescedEvents === "function"
          ? nativeEv.getCoalescedEvents()
          : [nativeEv];
      const effectiveSamples = samples.length > 0 ? samples : [nativeEv];

      if (
        toolState.tool === "eraser_partial" ||
        toolState.tool === "eraser_stroke"
      ) {
        let mutated = false;
        for (const sample of effectiveSamples) {
          const { px, py } = toLocalCoords(sample);
          const res = eraseInkAtPoint(
            itemsRef.current,
            px,
            py,
            Math.max(6, toolState.widthPx * 1.4),
            widthPx,
            heightPx,
            toolState.tool === "eraser_partial" ? "partial" : "stroke",
          );
          if (res) {
            for (const cmd of res.commands) historyRef.current.push(cmd);
            itemsRef.current = res.nextItems;
            mutated = true;
          }
        }
        if (mutated) {
          redraw();
          notifyHistory();
          scheduleSave(itemsRef.current);
        }
        return;
      }

      const preview = previewRef.current;
      if (!preview) return;

      if (preview.kind === "stroke") {
        for (const sample of effectiveSamples) {
          const { nx, ny } = toLocalCoords(sample);
          const last = preview.points[preview.points.length - 1];
          if (
            !last ||
            Math.hypot((nx - last[0]) * widthPx, (ny - last[1]) * heightPx) >=
              1.5
          ) {
            const pressure =
              sample.pressure > 0 ? Number(sample.pressure.toFixed(3)) : 0.5;
            preview.points.push([nx, ny, pressure]);
          }
        }
        redraw();
      } else if (preview.kind === "shape") {
        const last = effectiveSamples[effectiveSamples.length - 1];
        const { nx, ny } = toLocalCoords(last);
        preview.x2 = nx;
        preview.y2 = ny;
        redraw();
      }
    };

    const finishPointer = (e: React.PointerEvent<HTMLCanvasElement>) => {
      if (activePointerRef.current !== e.pointerId) return;
      activePointerRef.current = null;
      if (e.currentTarget.hasPointerCapture(e.pointerId)) {
        e.currentTarget.releasePointerCapture(e.pointerId);
      }

      const finished = previewRef.current;
      previewRef.current = null;
      if (!finished) return;

      historyRef.current.push({ type: "add", item: finished });
      itemsRef.current = [...itemsRef.current, finished];
      redraw();
      notifyHistory();
      scheduleSave(itemsRef.current);
    };

    const editText = (value: string) => {
      if (!pendingText) return;
      setPendingText({ ...pendingText, value });
      textDraft.current = value.trim()
        ? {
            kind: "free_text",
            id: textDraft.current?.id ?? crypto.randomUUID(),
            x: Number((pendingText.x / Math.max(widthPx, 1)).toFixed(5)),
            y: Number((pendingText.y / Math.max(heightPx, 1)).toFixed(5)),
            font_size_norm: Number(
              (toolState.fontSizePx / Math.max(widthPx, 1)).toFixed(5),
            ),
            font_family: "Inter, 'Segoe UI', sans-serif",
            color: toolState.color,
            text: value.trim(),
          }
        : null;
    };
    const commitPendingText = () => {
      const item = textDraft.current;
      textDraft.current = null;
      setPendingText(null);
      if (!item) return;
      historyRef.current.push({ type: "add", item });
      itemsRef.current = [...itemsRef.current, item];
      redraw();
      notifyHistory();
      scheduleSave(itemsRef.current);
    };

    const isInkActive = toolState.tool !== "read";

    return (
      <div
        className="absolute inset-0 z-10"
        style={{
          pointerEvents: isInkActive ? "auto" : "none",
          touchAction: isInkActive ? "none" : "auto",
        }}
      >
        <canvas
          ref={canvasRef}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={finishPointer}
          onPointerCancel={finishPointer}
          style={{
            width: `${widthPx}px`,
            height: `${heightPx}px`,
            display: "block",
            cursor: !isInkActive
              ? "default"
              : toolState.tool === "text"
                ? "text"
                : toolState.tool.startsWith("eraser")
                  ? "cell"
                  : "crosshair",
          }}
        />

        {failure && (
          <button
            className="hr-pill-btn pointer-events-auto absolute left-2 top-2 max-w-full"
            onClick={() => setRetry((v) => v + 1)}
          >
            {tr("Tinta belum dimuat. Ketuk untuk mencoba lagi.")}
          </button>
        )}
        {pendingText && (
          <textarea
            autoFocus
            value={pendingText.value}
            onChange={(e) => editText(e.target.value)}
            onBlur={commitPendingText}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                textDraft.current = null;
                setPendingText(null);
              } else if (
                (e.ctrlKey || e.metaKey) &&
                e.key === "Enter" &&
                !e.nativeEvent.isComposing
              ) {
                e.preventDefault();
                commitPendingText();
              }
            }}
            placeholder={tr("Ketik teks...")}
            rows={2}
            className="absolute z-20 min-w-36 rounded-xl px-2.5 py-1.5 outline-none"
            style={{
              left: `${Math.min(Math.max(4, pendingText.x), Math.max(4, widthPx - 160))}px`,
              top: `${Math.min(Math.max(4, pendingText.y), Math.max(4, heightPx - 54))}px`,
              fontSize: `${toolState.fontSizePx}px`,
              color: toolState.color,
              backgroundColor: "rgba(255, 255, 255, 0.94)",
              border: "1.5px solid rgba(28, 28, 30, 0.45)",
              boxShadow: "0 4px 14px rgba(0, 0, 0, 0.14)",
            }}
          />
        )}
      </div>
    );
  },
);
