import { tr } from "../../lib/i18n";
import { useEffect, useMemo } from "react";
import { ArrowUpRight, Copy, X } from "lucide-react";
import type { ExtractedFootnote } from "../../lib/footnoteEngine";

interface FootnotePopoverProps {
  footnote: ExtractedFootnote;
  onJumpToSource: () => void;
  onClose: () => void;
}

export function FootnotePopover({
  footnote,
  onJumpToSource,
  onClose,
}: FootnotePopoverProps) {
  const pos = useMemo(() => {
    const width = 340;
    const estH = 180;
    const centerX = footnote.anchorRect.left + footnote.anchorRect.width / 2;
    const left = Math.max(
      14,
      Math.min(window.innerWidth - width - 14, centerX - width / 2),
    );
    const spaceBelow = window.innerHeight - footnote.anchorRect.bottom;
    const top =
      spaceBelow >= estH + 20
        ? footnote.anchorRect.bottom + 8
        : Math.max(48, footnote.anchorRect.top - estH - 8);
    return { left, top };
  }, [footnote.anchorRect]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div
      onClick={(e) => e.stopPropagation()}
      className="hr-popover fixed z-50 w-[348px] max-w-[92vw] overflow-hidden"
      style={{
        left: `${pos.left}px`,
        top: `${pos.top}px`,
      }}
    >
      <div
        className="flex items-center justify-between border-b px-3.5 py-2.5 text-xs"
        style={{ borderColor: "var(--hr-border-subtle)" }}
      >
        <span className="font-semibold" style={{ color: "var(--hr-text)" }}>
          {tr("Catatan Kaki")} {footnote.label}
        </span>
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() =>
              void navigator.clipboard.writeText(footnote.plainText)
            }
            title={tr("Salin catatan kaki")}
            className="hr-icon-btn"
            style={{ width: 28, height: 28 }}
          >
            <Copy className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={onJumpToSource}
            title={tr("Lompat ke sumber catatan")}
            className="hr-btn-ghost"
            style={{ height: 28, padding: "0 10px" }}
          >
            <span>{tr("Lompat")}</span>
            <ArrowUpRight className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={onClose}
            className="hr-icon-btn"
            style={{ width: 28, height: 28 }}
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <div
        className="hr-reader-prose max-h-56 overflow-y-auto px-4 py-3 text-[13px] leading-relaxed"
        dangerouslySetInnerHTML={{ __html: footnote.html }}
      />
    </div>
  );
}
