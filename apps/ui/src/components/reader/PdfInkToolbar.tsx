import { tr } from "../../lib/i18n";
import {
  ArrowRight,
  Circle,
  Eraser,
  Highlighter,
  Minus,
  MousePointer2,
  PenTool,
  Redo2,
  Square,
  Trash2,
  Type,
  Undo2,
} from "lucide-react";
import type { InkLineStyle, InkShapeKind } from "../../lib/tauri";

export type ActiveInkTool =
  | "read"
  | "pen"
  | "highlighter"
  | "shape"
  | "text"
  | "eraser_partial"
  | "eraser_stroke";

export interface PdfInkToolState {
  tool: ActiveInkTool;
  color: string;
  opacity: number;
  widthPx: number;
  lineStyle: InkLineStyle;
  shape: InkShapeKind;
  fontSizePx: number;
}

export const DEFAULT_INK_TOOL_STATE: PdfInkToolState = {
  tool: "read",
  color: "#EF4444",
  opacity: 0.92,
  widthPx: 3,
  lineStyle: "solid",
  shape: "rect",
  fontSizePx: 16,
};

const INK_SWATCHES = [
  "#EF4444",
  "#F59E0B",
  "#10B981",
  "#475569",
  "#A855F7",
  "#111827",
];

interface PdfInkToolbarProps {
  state: PdfInkToolState;
  canUndo: boolean;
  canRedo: boolean;
  onChange: (patch: Partial<PdfInkToolState>) => void;
  onUndo: () => void;
  onRedo: () => void;
  onClearPage: () => void;
}

export function PdfInkToolbar({
  state,
  canUndo,
  canRedo,
  onChange,
  onUndo,
  onRedo,
  onClearPage,
}: PdfInkToolbarProps) {
  const isDrawing = state.tool !== "read";

  return (
    <div
      className="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-1.5 text-xs"
      style={{
        backgroundColor: "var(--hr-bg)",
        borderColor: "var(--hr-border-subtle)",
      }}
    >
      {/* Left: Tool Mode Switcher */}
      <div className="flex flex-wrap items-center gap-1">
        {(
          [
            {
              id: "read",
              label: tr("Pilih"),
              icon: <MousePointer2 className="h-3.5 w-3.5" />,
            },
            {
              id: "pen",
              label: tr("Pena"),
              icon: <PenTool className="h-3.5 w-3.5" />,
            },
            {
              id: "highlighter",
              label: tr("Stabilo"),
              icon: <Highlighter className="h-3.5 w-3.5" />,
            },
            {
              id: "shape",
              label: tr("Bentuk"),
              icon: <Square className="h-3.5 w-3.5" />,
            },
            {
              id: "text",
              label: tr("Teks"),
              icon: <Type className="h-3.5 w-3.5" />,
            },
            {
              id: "eraser_partial",
              label: tr("Hapus sebagian"),
              icon: <Eraser className="h-3.5 w-3.5" />,
            },
            {
              id: "eraser_stroke",
              label: tr("Hapus goresan"),
              icon: <Eraser className="h-3.5 w-3.5 opacity-60" />,
            },
          ] as { id: ActiveInkTool; label: string; icon: React.ReactNode }[]
        ).map((item) => {
          const active = state.tool === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => {
                if (item.id === "highlighter") {
                  onChange({
                    tool: item.id,
                    opacity: 0.38,
                    widthPx: Math.max(12, state.widthPx),
                  });
                } else if (item.id === "pen") {
                  onChange({
                    tool: item.id,
                    opacity: 0.95,
                    widthPx: Math.min(6, Math.max(2, state.widthPx)),
                  });
                } else {
                  onChange({ tool: item.id });
                }
              }}
              className="hr-btn-ghost"
              data-active={active}
              style={{ height: 28 }}
            >
              {item.icon}
              <span className="hidden md:inline">{item.label}</span>
            </button>
          );
        })}
      </div>

      {/* Center: Contextual Tool Properties */}
      {isDrawing && (
        <div className="flex flex-wrap items-center gap-3">
          {state.tool === "shape" && (
            <div className="flex items-center gap-0.5">
              {(
                [
                  {
                    id: "rect",
                    icon: <Square className="h-3.5 w-3.5" />,
                    title: tr("Persegi"),
                  },
                  {
                    id: "circle",
                    icon: <Circle className="h-3.5 w-3.5" />,
                    title: tr("Lingkaran"),
                  },
                  {
                    id: "ellipse",
                    icon: <span className="text-[11px]">⬭</span>,
                    title: tr("Elips"),
                  },
                  {
                    id: "line",
                    icon: <Minus className="h-3.5 w-3.5" />,
                    title: tr("Garis"),
                  },
                  {
                    id: "arrow",
                    icon: <ArrowRight className="h-3.5 w-3.5" />,
                    title: tr("Panah"),
                  },
                ] as {
                  id: InkShapeKind;
                  icon: React.ReactNode;
                  title: string;
                }[]
              ).map((sh) => (
                <button
                  key={sh.id}
                  type="button"
                  title={sh.title}
                  onClick={() => onChange({ shape: sh.id })}
                  className="hr-icon-btn"
                  data-active={state.shape === sh.id}
                  style={{ width: 28, height: 28 }}
                >
                  {sh.icon}
                </button>
              ))}
            </div>
          )}

          {state.tool !== "eraser_partial" &&
            state.tool !== "eraser_stroke" && (
              <div className="flex items-center gap-1.5">
                {INK_SWATCHES.map((hex) => {
                  const active =
                    state.color.toLowerCase() === hex.toLowerCase();
                  return (
                    <button
                      key={hex}
                      type="button"
                      onClick={() => onChange({ color: hex })}
                      className="h-4 w-4 rounded-full transition-transform hover:scale-110"
                      style={{
                        backgroundColor: hex,
                        boxShadow: active
                          ? "0 0 0 2px var(--hr-bg), 0 0 0 3.5px var(--hr-text)"
                          : "inset 0 0 0 1px rgba(128,128,128,0.35)",
                      }}
                    />
                  );
                })}
                <input
                  type="color"
                  value={state.color}
                  onChange={(e) => onChange({ color: e.target.value })}
                  className="h-4.5 w-4.5 cursor-pointer border-0 bg-transparent p-0"
                />
              </div>
            )}

          {state.tool === "text" ? (
            <div className="flex items-center gap-1.5">
              <span style={{ color: "var(--hr-text-muted)" }}>
                {tr("Ukuran")}
              </span>
              <input
                type="range"
                min={10}
                max={42}
                value={state.fontSizePx}
                onChange={(e) =>
                  onChange({ fontSizePx: Number(e.target.value) })
                }
                className="w-16"
              />
              <span className="w-6 tabular-nums">{state.fontSizePx}</span>
            </div>
          ) : (
            <div className="flex items-center gap-1.5">
              <span style={{ color: "var(--hr-text-muted)" }}>
                {state.tool.startsWith("eraser") ? "Radius" : tr("Tebal")}
              </span>
              <input
                type="range"
                min={1}
                max={
                  state.tool === "highlighter" ||
                  state.tool.startsWith("eraser")
                    ? 36
                    : 16
                }
                value={state.widthPx}
                onChange={(e) => onChange({ widthPx: Number(e.target.value) })}
                className="w-16"
              />
              <span className="w-5 tabular-nums">{state.widthPx}</span>
            </div>
          )}

          {(state.tool === "pen" || state.tool === "shape") && (
            <select
              value={state.lineStyle}
              onChange={(e) =>
                onChange({ lineStyle: e.target.value as InkLineStyle })
              }
              className="hr-select h-7 px-2 text-xs"
            >
              <option value="solid">Solid</option>
              <option value="dashed">{tr("Putus-putus")}</option>
              <option value="dotted">{tr("Titik")}</option>
            </select>
          )}

          {(state.tool === "highlighter" || state.tool === "shape") && (
            <div className="flex items-center gap-1.5">
              <span style={{ color: "var(--hr-text-muted)" }}>
                {tr("Opasitas")}
              </span>
              <input
                type="range"
                min={0.15}
                max={1}
                step={0.05}
                value={state.opacity}
                onChange={(e) => onChange({ opacity: Number(e.target.value) })}
                className="w-14"
              />
            </div>
          )}
        </div>
      )}

      {/* Right: Undo / Redo / Clear Page */}
      <div className="flex items-center gap-0.5">
        <button
          type="button"
          disabled={!canUndo}
          onClick={onUndo}
          title={tr("Urungkan (Ctrl+Z)")}
          className="hr-icon-btn disabled:opacity-35"
          style={{ width: 28, height: 28 }}
        >
          <Undo2 className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          disabled={!canRedo}
          onClick={onRedo}
          title={tr("Ulangi (Ctrl+Y)")}
          className="hr-icon-btn disabled:opacity-35"
          style={{ width: 28, height: 28 }}
        >
          <Redo2 className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={onClearPage}
          title={tr("Bersihkan tinta halaman ini")}
          className="hr-btn-ghost"
          data-danger="true"
          style={{ height: 28 }}
        >
          <Trash2 className="h-3.5 w-3.5" />
          <span className="hidden lg:inline">{tr("Bersihkan")}</span>
        </button>
      </div>
    </div>
  );
}
