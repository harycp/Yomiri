import { tr } from "../../lib/i18n";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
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
  const panel = useRef<HTMLDivElement>(null);
  const [copy, setCopy] = useState("");
  useLayoutEffect(() => {
    const el = panel.current!;
    const previous = document.activeElement;
    const place = () => {
      const anchor = footnote.anchorRect;
      const w = el.offsetWidth,
        h = el.offsetHeight;
      const left = Math.max(
        10,
        Math.min(
          window.innerWidth - w - 10,
          anchor.left + anchor.width / 2 - w / 2,
        ),
      );
      const below = anchor.bottom + 8;
      const top =
        below + h + 10 <= window.innerHeight ? below : anchor.top - h - 8;
      el.style.left = left + "px";
      el.style.top =
        Math.max(10, Math.min(window.innerHeight - h - 10, top)) + "px";
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(el);
    window.addEventListener("resize", place);
    el.focus({ preventScroll: true });
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", place);
      if (
        previous instanceof HTMLElement &&
        previous.isConnected &&
        el.contains(document.activeElement)
      )
        previous.focus({ preventScroll: true });
    };
  }, [footnote]);
  useEffect(() => {
    const outside = (e: PointerEvent) => {
      if (e.target instanceof Node && !panel.current?.contains(e.target))
        onClose();
    };
    document.addEventListener("pointerdown", outside, true);
    return () => document.removeEventListener("pointerdown", outside, true);
  }, [onClose]);
  return (
    <div
      ref={panel}
      role="dialog"
      aria-label={tr("Catatan Kaki")}
      tabIndex={-1}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") {
          e.preventDefault();
          onClose();
        }
      }}
      onClick={(e) => e.stopPropagation()}
      className="hr-popover fixed z-50 flex w-[348px] max-w-[calc(100vw-20px)] max-h-[calc(100dvh-20px)] flex-col overflow-hidden"
    >
      <div
        className="flex items-center justify-between border-b px-3.5 py-2.5 text-xs"
        style={{ borderColor: "var(--hr-border-subtle)" }}
      >
        <span
          className="min-w-0 truncate font-semibold"
          style={{ color: "var(--hr-text)" }}
        >
          {tr("Catatan Kaki")} {footnote.label}
        </span>
        <div className="flex shrink-0 items-center gap-1">
          <button
            type="button"
            onClick={async () => {
              try {
                await navigator.clipboard.writeText(footnote.plainText);
                setCopy(tr("Catatan kaki disalin."));
              } catch {
                setCopy(tr("Pilih teks untuk menyalin secara manual."));
              }
            }}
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
            aria-label={tr("Tutup")}
            onClick={onClose}
            className="hr-icon-btn"
            style={{ width: 28, height: 28 }}
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {copy && (
        <p role="status" className="px-4 py-1 text-xs">
          {copy}
        </p>
      )}
      <div
        className="hr-reader-prose min-h-0 max-h-56 overflow-y-auto overscroll-contain [overflow-wrap:anywhere] px-4 py-3 text-[13px] leading-relaxed"
        dangerouslySetInnerHTML={{ __html: footnote.html }}
      />
    </div>
  );
}
