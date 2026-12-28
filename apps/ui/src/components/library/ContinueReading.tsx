import { useMemo } from "react";
import { ChevronRight, X } from "lucide-react";
import { tr } from "../../lib/i18n";
import { recentUnfinished } from "../../lib/continueReading";
import { useYomiriStore } from "../../store/useYomiriStore";
import { JourneyCover } from "./JourneyCover";

export function ContinueReading() {
  const books = useYomiriStore((s) => s.books);
  const progress = useYomiriStore((s) => s.progressByBookId);
  const open = useYomiriStore((s) => s.openBookInTab);
  const update = useYomiriStore((s) => s.updateSettings);
  const recent = useMemo(
    () => recentUnfinished(books, progress),
    [books, progress],
  );
  if (!recent.length) return null;
  return (
    <section
      aria-label={tr("Lanjut membaca")}
      className="mb-5 border-b border-[var(--hr-border-subtle)] pb-4"
    >
      <div className="mb-1 flex items-center justify-between">
        <h2 className="text-sm font-semibold">{tr("Lanjut membaca")}</h2>
        <button
          className="hr-icon-btn"
          style={{ width: 40, height: 40 }}
          aria-label={tr("Sembunyikan Lanjut membaca")}
          title={tr("Sembunyikan Lanjut membaca")}
          onClick={() => update({ show_continue_reading: false })}
        >
          <X size={15} />
        </button>
      </div>
      <div className="flex snap-x gap-4 overflow-x-auto pb-1">
        {recent.map(({ book, position }) => (
          <button
            key={book.id}
            onClick={() => void open(book.id)}
            className="flex w-72 max-w-[90%] shrink-0 snap-start items-center gap-3 rounded-lg p-1.5 text-left hover:bg-[var(--hr-hover)]"
          >
            <div className="w-11 shrink-0">
              <JourneyCover book={book} />
            </div>
            <div className="min-w-0 flex-1">
              <p className="truncate text-sm font-medium">{book.title}</p>
              <p className="my-1.5 truncate text-xs text-[var(--hr-text-muted)] tabular-nums">
                {[
                  position.percentage.toFixed(1) + "%",
                  book.layout === "fixed" && position.page > 0
                    ? tr("Halaman {0}", position.page)
                    : position.chapter_title,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </p>
              <div className="h-0.5 overflow-hidden rounded bg-[var(--hr-border)]">
                <div
                  className="h-full bg-[var(--hr-text-muted)]"
                  style={{ width: Math.min(100, position.percentage) + "%" }}
                />
              </div>
            </div>
            <ChevronRight
              className="shrink-0 text-[var(--hr-text-muted)]"
              size={15}
            />
          </button>
        ))}
      </div>
    </section>
  );
}
