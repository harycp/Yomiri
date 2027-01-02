import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { Check, CheckSquare, Folder, RotateCcw, Trash2, X } from "lucide-react";
import { tr } from "../../lib/i18n";
import type { Book } from "../../lib/tauri";
import { useYomiriStore } from "../../store/useYomiriStore";
import { BookActionDialog, type ActionKind } from "./BookActionDialog";
import "./bookCollection.css";

function range(
  books: Book[],
  before: Set<string>,
  start: number,
  end: number,
  add: boolean,
) {
  if (!books[start] || !books[end]) return before;
  const next = new Set(before);
  for (let i = Math.min(start, end); i <= Math.max(start, end); i++) {
    if (add) next.add(books[i].id);
    else next.delete(books[i].id);
  }
  return next;
}

export function BookCollection({
  books,
  children,
  tools,
  source,
  trash,
  style,
  className,
  compact,
  onSelecting,
}: {
  books: Book[];
  children: (book: Book, index: number, confirmPurge: () => void) => ReactNode;
  compact?: boolean;
  onSelecting?: (selecting: boolean) => void;
  tools?: ReactNode;
  source?: string;
  trash?: boolean;
  className?: string;
  style?: CSSProperties;
}) {
  const [selection, setSelection] = useState<Set<string> | null>(null);
  const [action, setAction] = useState<ActionKind | null>(null);
  const hasDestination = useYomiriStore((s) =>
    s.shelves.some((shelf) => shelf.id !== source),
  );
  const trigger = useRef<HTMLButtonElement>(null);
  const grid = useRef<HTMLDivElement>(null);
  const anchor = useRef<{ id: string; before: Set<string> } | null>(null);
  const drag = useRef<{
    pointer: number;
    start: number;
    end: number;
    before: Set<string>;
  } | null>(null);
  const dragged = useRef(false);
  const selected = selection ? books.filter((b) => selection.has(b.id)) : [];
  // Reuse the rendered covers while dragging across a large collection.
  const cards = useMemo(
    () =>
      books.map((book, i) =>
        children(book, i, () => {
          if (!trash) return;
          setSelection(new Set([book.id]));
          setAction("purge");
        }),
      ),
    [books, children, trash],
  );
  const all = selected.length === books.length;
  const disabled = !selected.length;

  function exit() {
    drag.current = null;
    anchor.current = null;
    setSelection(null);
    requestAnimationFrame(() =>
      trigger.current?.focus({ preventScroll: true }),
    );
  }
  function selectAll() {
    setSelection(new Set(books.map((b) => b.id)));
    anchor.current = null;
  }
  function toggle(i: number, extend: boolean) {
    const base = extend ? anchor.current : null;
    const from = base ? books.findIndex((b) => b.id === base.id) : -1;
    if (base && from >= 0) {
      setSelection(range(books, base.before, from, i, true));
      return;
    }
    const current = selection ?? new Set<string>();
    anchor.current = { id: books[i].id, before: current };
    setSelection(range(books, current, i, i, !current.has(books[i].id)));
  }
  function cancelDrag() {
    if (drag.current) {
      setSelection(drag.current.before);
      anchor.current = null;
    }
    drag.current = null;
  }

  const active = selection !== null;
  useEffect(() => {
    if (!active || !onSelecting) return;
    onSelecting(true);
    return () => onSelecting(false);
  }, [active, onSelecting]);
  useEffect(() => {
    if (!active) return;
    const back = (event: Event) => {
      const dialog = document.querySelector<HTMLDialogElement>("dialog[open]");
      if (dialog) {
        if (event.type === "popstate" && dialog.matches(".hr-book-action")) {
          event.stopImmediatePropagation();
          window.history.pushState({ yomiriBack: true }, "");
          dialog.dispatchEvent(new Event("cancel", { cancelable: true }));
        }
        return;
      }
      event.stopImmediatePropagation();
      if (drag.current) cancelDrag();
      else exit();
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") back(event);
    };
    window.addEventListener("keydown", escape, true);
    window.addEventListener("popstate", back, true);
    return () => {
      window.removeEventListener("keydown", escape, true);
      window.removeEventListener("popstate", back, true);
    };
  }, [active]);

  if (!books.length) return null;
  return (
    <div
      className="hr-collection"
      data-compact={compact}
      onKeyDown={(e) => {
        if (
          action ||
          (e.target instanceof HTMLElement &&
            (e.target.isContentEditable ||
              e.target.closest("input, textarea, select, dialog")))
        )
          return;
        if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") {
          e.preventDefault();
          selectAll();
          if (!active)
            requestAnimationFrame(() =>
              grid.current
                ?.querySelector<HTMLElement>("[role=checkbox]")
                ?.focus(),
            );
        }
      }}
    >
      {action && (
        <BookActionDialog
          kind={action}
          source={source}
          books={selected}
          close={(failed) => {
            setAction(null);
            if (failed?.size) {
              anchor.current = null;
              setSelection(failed);
            } else if (failed) exit();
          }}
        />
      )}
      {!selection ? (
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          {tools}
          <button
            type="button"
            ref={trigger}
            className="hr-pill-btn ml-auto"
            aria-keyshortcuts="Control+A Meta+A"
            onClick={() => {
              setSelection(new Set());
              requestAnimationFrame(() =>
                grid.current
                  ?.querySelector<HTMLElement>("[role=checkbox]")
                  ?.focus({ preventScroll: true }),
              );
            }}
          >
            <CheckSquare size={15} />
            {tr("Pilih buku")}
          </button>
        </div>
      ) : (
        <div
          className="hr-book-tools"
          role="group"
          aria-label={tr("Pilih buku")}
        >
          <div className="flex items-center gap-2">
            <button
              className="hr-pill-btn"
              onClick={() => {
                if (all) {
                  anchor.current = null;
                  setSelection(new Set());
                } else selectAll();
              }}
            >
              {all ? tr("Kosongkan pilihan") : tr("Pilih semua")}
            </button>
            <span role="status" className="tabular-nums">
              {tr("{0} dari {1} dipilih", selected.length, books.length)}
            </span>
            <button
              className="hr-icon-btn ml-auto"
              aria-label={tr("Batal")}
              onClick={exit}
            >
              <X size={17} />
            </button>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {trash ? (
              <button
                className="hr-pill-btn"
                disabled={disabled}
                onClick={() => setAction("restore")}
              >
                <RotateCcw size={15} />
                {tr("Pulihkan")}
              </button>
            ) : (
              <>
                {hasDestination && (
                  <button
                    className="hr-pill-btn"
                    disabled={disabled}
                    onClick={() => setAction("shelf")}
                  >
                    <Folder size={15} />
                    {tr("Kelola rak")}
                  </button>
                )}
                {source && (
                  <button
                    className="hr-pill-btn"
                    disabled={disabled}
                    onClick={() => setAction("remove")}
                  >
                    {tr("Keluarkan dari rak")}
                  </button>
                )}
              </>
            )}
            <button
              className="hr-pill-btn"
              disabled={disabled}
              data-danger={!!trash}
              onClick={() => setAction(trash ? "purge" : "trash")}
            >
              <Trash2 size={15} />
              {trash ? tr("Hapus Permanen") : tr("Pindahkan ke Sampah")}
            </button>
          </div>
        </div>
      )}
      {active && (
        <p className="mb-3 text-xs text-[var(--hr-text-muted)]">
          {tr("Seret tanda pilih untuk memilih beberapa buku.")}
        </p>
      )}
      <div className={className} style={style} ref={grid}>
        {books.map((book, i) => {
          const checked = selection?.has(book.id);
          return (
            <div
              key={book.id}
              className="hr-book-item"
              data-index={i}
              onClickCapture={(e) => {
                if (!active && (e.ctrlKey || e.metaKey || e.shiftKey)) {
                  e.preventDefault();
                  e.stopPropagation();
                  toggle(i, e.shiftKey);
                  requestAnimationFrame(() =>
                    grid.current
                      ?.querySelectorAll<HTMLElement>("[role=checkbox]")
                      [i]?.focus({ preventScroll: true }),
                  );
                }
              }}
            >
              <div inert={active}>{cards[i]}</div>
              {selection && (
                <button
                  type="button"
                  role="checkbox"
                  aria-checked={checked}
                  aria-label={[book.title, book.author]
                    .filter(Boolean)
                    .join(" · ")}
                  title={tr("Seret tanda pilih untuk memilih beberapa buku.")}
                  className="hr-book-check"
                  onKeyDown={(e) => {
                    if (
                      ![
                        "ArrowDown",
                        "ArrowUp",
                        "ArrowLeft",
                        "ArrowRight",
                      ].includes(e.key)
                    )
                      return;
                    e.preventDefault();
                    const next =
                      i +
                      (e.key === "ArrowDown" || e.key === "ArrowRight"
                        ? 1
                        : -1);
                    if (!books[next]) return;
                    if (e.shiftKey) {
                      anchor.current ??= { id: book.id, before: selection };
                      toggle(next, true);
                    }
                    grid.current
                      ?.querySelectorAll<HTMLElement>("[role=checkbox]")
                      [next]?.focus();
                  }}
                  onClick={(e) => {
                    if (!dragged.current || e.detail === 0)
                      toggle(i, e.shiftKey);
                    dragged.current = false;
                  }}
                  onPointerDown={(e) => {
                    if (!e.isPrimary || e.button !== 0 || drag.current) return;
                    dragged.current = false;
                    drag.current = {
                      pointer: e.pointerId,
                      start: i,
                      end: i,
                      before: selection,
                    };
                    e.currentTarget.setPointerCapture(e.pointerId);
                  }}
                  onPointerMove={(e) => {
                    const d = drag.current;
                    if (!d || d.pointer !== e.pointerId) return;
                    const hit = document
                      .elementFromPoint(e.clientX, e.clientY)
                      ?.closest<HTMLElement>(".hr-book-item");
                    if (!hit || hit.parentElement !== grid.current) return;
                    const end = Number(hit.dataset.index);
                    if (end === d.end) return;
                    dragged.current = true;
                    d.end = end;
                    anchor.current = { id: book.id, before: d.before };
                    setSelection(
                      range(
                        books,
                        d.before,
                        d.start,
                        end,
                        !d.before.has(book.id),
                      ),
                    );
                  }}
                  onPointerUp={(e) => {
                    if (e.pointerId === drag.current?.pointer)
                      drag.current = null;
                  }}
                  onLostPointerCapture={(e) => {
                    if (e.pointerId === drag.current?.pointer) cancelDrag();
                  }}
                  onPointerCancel={cancelDrag}
                  onContextMenu={(e) => e.preventDefault()}
                >
                  <span aria-hidden="true">
                    <span>
                      {checked && <Check size={15} strokeWidth={3} />}
                    </span>
                  </span>
                </button>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
