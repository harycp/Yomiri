import { tr, type Message } from "../../lib/i18n";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  BookMarked,
  BookOpen,
  Copy,
  Pencil,
  Globe,
  Highlighter,
  Image as ImageIcon,
  MessageSquarePlus,
  Search,
  Strikethrough,
  Underline,
  Volume2,
  Waves,
} from "lucide-react";
import { HIGHLIGHT_PALETTES } from "../../lib/highlightEngine";
import type { HighlightStyle } from "../../lib/tauri";

export interface SelectionPopoverAnchor {
  text: string;
  rect: { left: number; top: number; bottom: number; width: number };
}

interface SelectionPopoverProps {
  anchor: SelectionPopoverAnchor;
  initialStyle?: HighlightStyle;
  initialColor?: string;
  onHighlight: (
    style: HighlightStyle,
    colorHex: string,
  ) => Promise<void> | void;
  onAddNote: (style: HighlightStyle, colorHex: string) => Promise<void> | void;
  onCopy: (text: string) => void;
  onCorrect?: (text: string) => void;
  onQuoteCard: (text: string) => void;
  onLookupDictionary?: (text: string) => void;
  onStudy?: (text: string) => void;
  onReadFromHere?: (text: string) => void;
  onSearchInBook?: (text: string) => void;
  onSearchWeb: (text: string) => void;
  onDismiss: () => void;
}

const STYLE_OPTIONS: {
  id: HighlightStyle;
  label: Message;
  icon: React.ReactNode;
}[] = [
  {
    id: "background",
    label: "Sorotan",
    icon: <Highlighter className="h-3.5 w-3.5" />,
  },
  {
    id: "underline",
    label: "Garis Bawah",
    icon: <Underline className="h-3.5 w-3.5" />,
  },
  {
    id: "wavy",
    label: "Bergelombang",
    icon: <Waves className="h-3.5 w-3.5" />,
  },
  {
    id: "strikethrough",
    label: "Coret",
    icon: <Strikethrough className="h-3.5 w-3.5" />,
  },
];

export function SelectionPopover({
  anchor,
  initialStyle = "background",
  initialColor,
  onHighlight,
  onAddNote,
  onCopy,
  onQuoteCard,
  onCorrect,
  onLookupDictionary,
  onStudy,
  onReadFromHere,
  onSearchInBook,
  onSearchWeb,
  onDismiss,
}: SelectionPopoverProps) {
  const [style, setStyle] = useState<HighlightStyle>(initialStyle);
  const [customHex, setCustomHex] = useState<string>(
    initialColor || HIGHLIGHT_PALETTES[initialStyle][0],
  );
  const [submitting, setSubmitting] = useState(false);
  const submittingRef = useRef(false);
  const popoverRef = useRef<HTMLDivElement | null>(null);

  const palette = HIGHLIGHT_PALETTES[style];

  const runOnce = async (fn: () => Promise<void> | void) => {
    if (submittingRef.current) return;
    submittingRef.current = true;
    setSubmitting(true);
    try {
      await fn();
    } finally {
      submittingRef.current = false;
      setSubmitting(false);
    }
  };

  const pos = useMemo(() => {
    const estW = Math.min(372, Math.max(280, window.innerWidth - 16));
    const estH = window.innerWidth < 480 ? 166 : 136;
    const centerX = anchor.rect.left + anchor.rect.width / 2;
    const left = Math.max(
      8,
      Math.min(window.innerWidth - estW - 8, centerX - estW / 2),
    );
    const preferTop = anchor.rect.top - estH - 12;
    const top =
      preferTop >= 56
        ? preferTop
        : Math.min(window.innerHeight - estH - 24, anchor.rect.bottom + 12);
    return { left, top };
  }, [anchor.rect]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") onDismiss();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onDismiss]);

  return (
    <div
      ref={popoverRef}
      onMouseDown={(e) => e.stopPropagation()}
      onClick={(e) => e.stopPropagation()}
      className="hr-popover fixed z-50 w-[372px] max-w-[calc(100vw-24px)] p-2.5"
      style={{
        left: `${pos.left}px`,
        top: `${pos.top}px`,
      }}
    >
      {/* Row 1: Style switcher + Color Swatches + Custom Color Picker */}
      <div
        className="flex items-center justify-between gap-2 border-b pb-2"
        style={{ borderColor: "var(--hr-border-subtle)" }}
      >
        <div className="flex items-center gap-0.5">
          {STYLE_OPTIONS.map((opt) => {
            const active = style === opt.id;
            return (
              <button
                key={opt.id}
                type="button"
                disabled={submitting}
                title={tr(opt.label)}
                onClick={() => {
                  setStyle(opt.id);
                  setCustomHex(HIGHLIGHT_PALETTES[opt.id][0]);
                }}
                className="hr-icon-btn disabled:opacity-50"
                data-active={active}
                style={{ width: 28, height: 28 }}
              >
                {opt.icon}
              </button>
            );
          })}
        </div>

        <div className="flex items-center gap-1.5">
          {palette.map((hex) => {
            const active = customHex.toLowerCase() === hex.toLowerCase();
            return (
              <button
                key={hex}
                type="button"
                disabled={submitting}
                title={tr("Sorot ({0})", hex)}
                onClick={() => {
                  setCustomHex(hex);
                  void runOnce(() => onHighlight(style, hex));
                }}
                className="h-4.5 w-4.5 rounded-full transition-transform hover:scale-110 disabled:opacity-50"
                style={{
                  backgroundColor: hex,
                  boxShadow: active
                    ? "0 0 0 2px var(--hr-elevated), 0 0 0 3.5px var(--hr-text)"
                    : "inset 0 0 0 1px rgba(128,128,128,0.35)",
                }}
              />
            );
          })}
          <label
            title={tr("Pilih warna kustom")}
            className="flex h-4.5 w-4.5 cursor-pointer items-center justify-center overflow-hidden rounded-full"
            style={{
              background:
                "conic-gradient(#d9777b, #d9b36c, #8fb583, #6e92b5, #b494c4, #d9777b)",
              boxShadow: "inset 0 0 0 1px rgba(128,128,128,0.35)",
            }}
          >
            <input
              type="color"
              disabled={submitting}
              value={customHex}
              onChange={(e) => {
                setCustomHex(e.target.value);
                void runOnce(() => onHighlight(style, e.target.value));
              }}
              className="h-0 w-0 opacity-0"
            />
          </label>
        </div>
      </div>

      {/* Row 2: Quick Actions */}
      <div className="mt-2 flex flex-wrap items-center justify-between gap-1">
        <button
          type="button"
          disabled={submitting}
          onClick={() => void runOnce(() => onAddNote(style, customHex))}
          className="hr-pill-btn disabled:opacity-50"
          data-active="true"
          style={{ height: 30, padding: "0 12px", fontSize: 12 }}
        >
          <MessageSquarePlus className="h-3.5 w-3.5" />
          <span>{submitting ? tr("Menyimpan…") : tr("Catatan")}</span>
        </button>

        <button
          type="button"
          onClick={() => onCopy(anchor.text)}
          title={tr("Salin teks")}
          className="hr-btn-ghost"
          style={{ color: "var(--hr-text)" }}
        >
          <Copy className="h-3.5 w-3.5" />
          <span>{tr("Salin")}</span>
        </button>

        <button
          type="button"
          onClick={() => onQuoteCard(anchor.text)}
          title={tr("Buat kartu kutipan")}
          className="hr-btn-ghost"
          style={{ color: "var(--hr-text)" }}
        >
          <ImageIcon className="h-3.5 w-3.5" />
          <span>{tr("Kartu")}</span>
        </button>

        {onLookupDictionary && (
          <button
            type="button"
            onClick={() => onLookupDictionary(anchor.text)}
            title={tr("Cari arti di kamus lokal")}
            className="hr-btn-ghost"
            style={{ color: "var(--hr-text)" }}
          >
            <BookMarked className="h-3.5 w-3.5" />
            <span>{tr("Arti")}</span>
          </button>
        )}

        {onStudy && (
          <button type="button" onClick={() => onStudy(anchor.text)}
            title={tr("Tinjau konteks")} aria-label={tr("Tinjau konteks")}
            className="hr-btn-ghost flex min-h-9 min-w-9 items-center justify-center">
            <BookOpen className="h-4 w-4" />
          </button>
        )}
        {onReadFromHere && (
          <button
            type="button"
            onClick={() => onReadFromHere(anchor.text)}
            title={tr("Bacakan dari teks ini")}
            className="hr-icon-btn"
            style={{ width: 30, height: 30 }}
          >
            <Volume2 className="h-3.5 w-3.5" />
          </button>
        )}

        {onCorrect && (
          <button type="button" className="hr-icon-btn" title={tr("Koreksi teks")}
            aria-label={tr("Koreksi teks")} onClick={() => onCorrect(anchor.text)}>
            <Pencil className="h-3.5 w-3.5" />
          </button>
        )}
        {onSearchInBook && (
          <button
            type="button"
            onClick={() => onSearchInBook(anchor.text)}
            title={tr("Cari di buku")}
            className="hr-icon-btn"
            style={{ width: 30, height: 30 }}
          >
            <Search className="h-3.5 w-3.5" />
          </button>
        )}

        <button
          type="button"
          onClick={() => onSearchWeb(anchor.text)}
          title={tr("Cari di web")}
          className="hr-icon-btn"
          style={{ width: 30, height: 30 }}
        >
          <Globe className="h-3.5 w-3.5" />
        </button>
      </div>
    </div>
  );
}
