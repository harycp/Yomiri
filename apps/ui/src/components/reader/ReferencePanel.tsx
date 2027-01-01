import {
  analyzePdfDocumentProfile,
  reflowPdfPage,
} from "../../lib/pdfReflowEngine";
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useState,
  useRef,
  type RefObject,
} from "react";
import {
  ArrowLeft,
  ArrowRight,
  Bookmark,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  Minus,
  Plus,
  X,
} from "lucide-react";
import { tr } from "../../lib/i18n";
import { useYomiriStore } from "../../store/useYomiriStore";
import {
  buildYomiriUrl,
  closeBook,
  referenceBook,
  getBookSection,
  getOcrPage,
  lookupDictionaryWord,
  listNotes,
  listBookmarks,
  createBookmark,
  type OpenedBookSession,
  type Note,
  type Bookmark as Mark,
  type TocNode,
} from "../../lib/tauri";
import { locateExample } from "../../lib/highlightEngine";
import { resolveInternalLink, resolveXPath } from "../../lib/readerEngine";
import {
  bibliography,
  capturePoint,
  sameReference,
  emptyTrail,
  localIllustration,
  previewScale,
  sectionNumber,
  travel,
  visit,
  type ReferencePoint,
} from "../../lib/readerReferences";

interface Props {
  primary: OpenedBookSession;
  sheet: boolean;
  start: number;
  primaryReflow: boolean;
  origin: string;
  outline: TocNode[];
  onClose: () => void;
  onOpen: (point: ReferencePoint) => void;
  onSaved: (mark: Mark) => void;
  onImage: (src: string) => void;
}

export function Illustration({
  src,
  onClose,
}: {
  src: string;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const [failed, setFailed] = useState(false);
  const [scale, setScale] = useState(1);
  useEffect(() => {
    const el = ref.current!;
    el.showModal();
    return () => el.close();
  }, []);
  return (
    <dialog
      ref={ref}
      aria-label={tr("Pratinjau gambar")}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onKeyDown={(e) => e.stopPropagation()}
      className="hr-safe-top hr-safe-bottom m-auto h-[95dvh] w-[96vw] rounded-2xl bg-[var(--hr-bg)] text-[var(--hr-text)] backdrop:bg-black/60"
    >
      <div className="flex h-full flex-col">
        <div className="flex items-center justify-end gap-2 p-2">
          <button
            className="hr-icon-btn"
            aria-label={tr("Perkecil")}
            disabled={scale <= 1}
            onClick={() => setScale(scale - 0.5)}
          >
            <Minus size={16} />
          </button>
          <button
            className="hr-btn-ghost tabular-nums"
            onClick={() => setScale(1)}
          >
            {scale * 100}%
          </button>
          <button
            className="hr-icon-btn"
            aria-label={tr("Perbesar")}
            disabled={scale >= 5}
            onClick={() => setScale(scale + 0.5)}
          >
            <Plus size={16} />
          </button>
          <button
            className="hr-icon-btn"
            aria-label={tr("Tutup")}
            onClick={onClose}
          >
            <X size={18} />
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-auto overscroll-contain">
          {failed ? (
            <p role="alert" className="p-4">
              {tr("Gambar tidak dapat dimuat.")}
            </p>
          ) : (
            <img
              onError={() => setFailed(true)}
              src={src}
              alt={tr("Pratinjau gambar")}
              style={{
                width: scale * 100 + "%",
                height: scale * 100 + "%",
                maxWidth: "none",
                objectFit: "contain",
              }}
            />
          )}
        </div>
      </div>
    </dialog>
  );
}

interface PageProps {
  session: OpenedBookSession;
  point: ReferencePoint;
  origin: string;
  reflow: boolean;
  onImage: (src: string) => void;
  go: (p: ReferencePoint) => void;
  scroll: RefObject<HTMLDivElement | null>;
  positioned: RefObject<boolean>;
}
function Page({
  session,
  point,
  origin,
  reflow,
  onImage,
  go,
  scroll,
  positioned,
}: PageProps) {
  const { book, index, anchor, offset, xpath, noteAnchor } = point;
  const [missing, setMissing] = useState(false);
  const [status, setStatus] = useState<string>(tr("Memuat…"));
  // Position after React removes the loading notice. Scheduling against an
  // animation frame alone can race the commit and shift the restored offset.
  const [placement, setPlacement] = useState<{ apply: () => void }>();
  useLayoutEffect(() => {
    placement?.apply();
  }, [placement]);
  const host = useRef<HTMLDivElement>(null);
  const [retry, setRetry] = useState(0);
  const actions = useRef({ go, onImage });
  actions.current = { go, onImage };
  useEffect(() => {
    positioned.current = false;
    setMissing(false);
    const container = host.current!,
      pane = scroll.current!;
    const shadow =
      container.shadowRoot ?? container.attachShadow({ mode: "open" });
    const article = document.createElement("article");
    const style = document.createElement("style");
    style.textContent =
      "article{overflow-wrap:anywhere;line-height:1.75} img,svg,video,canvas{max-width:100%;height:auto}img{cursor:zoom-in}pre{white-space:pre-wrap}a{color:inherit;text-decoration:underline}table{display:block;overflow:auto}";
    shadow.replaceChildren(style, article);
    let live = true,
      release: (() => void) | undefined,
      cancel: (() => void) | undefined;
    let canvas: HTMLCanvasElement | undefined;
    setPlacement(undefined);
    let detach: (() => void) | undefined;
    setStatus(tr("Memuat…"));
    pane.scrollTop = 0;
    const format = session.book.format.toLowerCase();
    let href = session.sections[index]?.href ?? "";
    function click(e: MouseEvent) {
      const target = e.target;
      if (!(target instanceof Element)) return;
      const a = target.closest("a");
      if (a) {
        e.preventDefault();
        if (!a.hasAttribute("href")) return;
        const resolved = resolveInternalLink(
          index,
          href,
          a.getAttribute("href") ?? "",
          session.sections,
        );
        if (resolved)
          actions.current.go({
            book,
            index: resolved.sectionIndex,
            anchor: resolved.fragment,
          });
        else setMissing(true);
      } else if (target instanceof HTMLImageElement) {
        const src = target.currentSrc || target.src;
        if (
          localIllustration(src, origin, book) ||
          src === buildYomiriUrl(origin, "book/" + book + "/page/" + index)
        )
          actions.current.onImage(src);
      }
    }
    article.addEventListener("click", click);
    article.addEventListener("auxclick", (e) => e.preventDefault());
    async function render() {
      if (
        !Number.isSafeInteger(index) ||
        index < 0 ||
        index >= (session.sections.length || session.metadata.page_count || 1)
      )
        throw Error();
      if (format === "pdf") {
        const { acquirePdfDocument } = await import(
          "../../lib/pdfDocumentCache"
        );
        if (!live) return;
        const lease = await acquirePdfDocument(book, origin);
        if (!live) {
          lease.release();
          return;
        }
        release = lease.release;
        const doc = lease.doc;
        if (reflow) {
          const [profile, ocr] = await Promise.all([
            analyzePdfDocumentProfile(doc),
            getOcrPage(book, index).catch(() => null),
          ]);
          if (!live) return;
          const text = await reflowPdfPage(doc, index, profile, ocr);
          if (!live) return;
          if (!text.plainText.trim()) throw Error();
          article.innerHTML = text.html;
        } else {
          const page = await doc.getPage(index + 1);
          if (!live) return;
          const view = page.getViewport({ scale: 1 });
          const scale = previewScale(
            view.width,
            view.height,
            Math.max(640, container.clientWidth),
            window.devicePixelRatio || 1,
          );
          if (scale === null) throw Error();
          const viewport = page.getViewport({ scale });
          canvas = document.createElement("canvas");
          canvas.width = Math.max(1, Math.floor(viewport.width));
          canvas.height = Math.max(1, Math.floor(viewport.height));
          canvas.style.width = "100%";
          const context = canvas.getContext("2d");
          if (!context) throw Error();
          const task = page.render({
            canvas,
            canvasContext: context,
            viewport,
          });
          cancel = () => task.cancel();
          await task.promise;
          if (!live) return;
          article.append(canvas);
        }
      } else if (session.layout === "fixed") {
        const image = new Image();
        image.alt = tr("Halaman {0}", index + 1);
        image.src = buildYomiriUrl(origin, "book/" + book + "/page/" + index);
        await image.decode();
        if (!live) return;
        article.append(image);
      } else {
        // Use only the same host-sanitized section HTML as the primary reader.
        const data = await getBookSection(book, index);
        if (!live) return;
        href = data.href;
        article.innerHTML = data.html;
      }
      if (!live) return;
      // Resolve locations only inside this shadow tree. Late-loading figures
      // can move the requested paragraph, but must never fight a manual scroll.
      let target: Element | Range | null = null;
      if (anchor)
        target =
          shadow.getElementById(anchor) ??
          shadow.querySelector('a[name="' + CSS.escape(anchor) + '"]');
      else if (xpath) target = resolveXPath(xpath, article);
      else if (noteAnchor) {
        try {
          target = locateExample(article, noteAnchor);
        } catch {
          target = null;
        }
      }
      if (!target && (anchor || xpath || noteAnchor)) setMissing(true);
      const restore = () => {
        if (!live) return;
        if (offset !== undefined) pane.scrollTop = offset;
        else if (target)
          pane.scrollTop =
            target.getBoundingClientRect().top -
            pane.getBoundingClientRect().top +
            pane.scrollTop;
        positioned.current = true;
      };
      setStatus("");
      setPlacement({ apply: restore });
      const pending = Array.from(article.querySelectorAll("img")).filter(
        (img) => !img.complete,
      );
      if (pending.length && (offset !== undefined || target)) {
        const stop = () => {
          for (const img of pending) {
            img.removeEventListener("load", restore);
            img.removeEventListener("error", restore);
          }
          for (const key of inputs) pane.removeEventListener(key, stop, true);
        };
        const inputs = ["wheel", "touchstart", "pointerdown", "keydown"];
        for (const key of inputs) pane.addEventListener(key, stop, true);
        for (const img of pending) {
          img.addEventListener("load", restore);
          img.addEventListener("error", restore);
        }
        detach = stop;
      }
    }
    void render().catch(() => {
      if (live)
        setStatus(
          tr("Halaman belum tersedia. Coba tampilan asli atau buka ulang."),
        );
    });
    return () => {
      live = false;
      positioned.current = false;
      detach?.();
      cancel?.();
      if (canvas) canvas.width = canvas.height = 0;
      release?.();
      shadow.replaceChildren();
    };
  }, [
    book,
    index,
    anchor,
    offset,
    xpath,
    noteAnchor,
    session,
    origin,
    reflow,
    scroll,
    retry,
    positioned,
  ]);
  return (
    <>
      {status && (
        <p role="status" className="text-sm text-[var(--hr-text-muted)]">
          {status}{" "}
          {status !== tr("Memuat…") && (
            <button
              className="hr-btn-ghost"
              onClick={() => setRetry((n) => n + 1)}
            >
              {tr("Coba lagi")}
            </button>
          )}
        </p>
      )}
      {missing && (
        <p role="status" className="text-xs">
          {tr("Tujuan tidak ditemukan.")}
        </p>
      )}
      <div ref={host} hidden={!!status} />
    </>
  );
}

function Dictionary() {
  const [query, setQuery] = useState("");
  const [result, setResult] = useState("");
  const token = useRef(0);
  return (
    <form
      onSubmit={async (e) => {
        e.preventDefault();
        const id = ++token.current;
        if (!query.trim()) return;
        setResult(tr("Memuat…"));
        try {
          const data = await lookupDictionaryWord(query.trim());
          if (id === token.current)
            setResult(
              data.entries
                .slice(0, 12)
                .map(
                  (x) =>
                    x.dictionary_name +
                    " · " +
                    x.headword +
                    "\n" +
                    x.plain_text,
                )
                .join("\n\n") || tr("Tidak ada entri kamus lokal."),
            );
        } catch {
          if (id === token.current) setResult(tr("Kamus tidak tersedia."));
        }
      }}
    >
      <div className="flex gap-2">
        <input
          className="hr-input min-w-0 flex-1"
          maxLength={100}
          aria-label={tr("Kamus lokal")}
          placeholder={tr("Kamus lokal")}
          value={query}
          onChange={(e) => {
            token.current++;
            setQuery(e.target.value);
            setResult("");
          }}
        />
        <button className="hr-pill-btn" disabled={!query.trim()}>
          {tr("Cari")}
        </button>
      </div>
      <p className="mt-3 whitespace-pre-wrap break-words" role="status">
        {result}
      </p>
    </form>
  );
}

// A rapid switch A → B → A can leave both lookups in flight. Share the
// pending open and release it exactly once, unless a reader tab owns it now.
const previews = new Map<
  string,
  { users: number; session: Promise<OpenedBookSession | null> }
>();
function borrow(book: string) {
  let entry = previews.get(book);
  if (!entry) {
    entry = { users: 0, session: referenceBook(book) };
    previews.set(book, entry);
    const opened = entry;
    const invalidate = () => {
      if (previews.get(book) === opened) previews.delete(book);
    };
    void opened.session.then((s) => {
      if (!s || s.book.id !== book || s.book.deleted_at) invalidate();
    }, invalidate);
  }
  entry.users++;
  const held = entry;
  return {
    session: held.session,
    release() {
      held.users--;
      const dispose = () => {
        if (held.users || previews.get(book) !== held) return;
        previews.delete(book);
        if (!useYomiriStore.getState().openTabs.some((t) => t.bookId === book))
          void closeBook(book).catch(() => {});
      };
      void held.session.then(dispose, dispose);
    },
  };
}

export function ReferencePanel(p: Props) {
  const { primary, origin, start, onClose } = p;
  const books = useYomiriStore((s) => s.books);
  const [point, setPoint] = useState<ReferencePoint>({
    book: primary.book.id,
    index: start,
  });
  const [trail, setTrail] = useState(emptyTrail<ReferencePoint>);
  const [view, setView] = useState<"page" | "notes" | "dictionary">("page");
  const [reflow, setReflow] = useState(
    !p.primaryReflow && primary.book.format.toLowerCase() === "pdf",
  );
  const [session, setSession] = useState<OpenedBookSession | null>(primary);
  const [notes, setNotes] = useState<Note[]>([]);
  const [marks, setMarks] = useState<Mark[]>([]);
  const [input, setInput] = useState(String(start + 1));
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);
  const [notesStatus, setNotesStatus] = useState<
    "loading" | "ready" | "failed"
  >("loading");
  const [opening, setOpening] = useState(false);
  const [marksFailed, setMarksFailed] = useState(false);
  const [saving, setSaving] = useState(false);
  const positioned = useRef(false);
  const pinning = useRef(false);
  const [loading, setLoading] = useState(true);
  const scroll = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLElement>(null);
  const close = useRef<HTMLButtonElement>(null);
  const request = useRef(0);
  const book = point.book;
  const active =
    session?.book.id === book && !session.book.deleted_at ? session : null;
  const total = active
    ? Math.max(1, active.sections.length || active.metadata.page_count || 1)
    : 1;
  const outline = book === primary.book.id ? p.outline : active?.toc;
  const bib = useMemo(
    () => (active && outline ? bibliography(outline, active.sections) : null),
    [active, outline],
  );
  const title =
    active?.sections[point.index]?.title || tr("Bagian {0}", point.index + 1);
  const pdf = active?.book.format.toLowerCase() === "pdf";
  const sheet = p.sheet;
  useLayoutEffect(() => {
    const previous = document.activeElement;
    close.current?.focus({ preventScroll: true });
    return () => {
      if (previous instanceof HTMLElement)
        previous.focus({ preventScroll: true });
    };
  }, []);
  const primaryId = primary.book.id;
  // A background progress save publishes a new session object. Keep the
  // preview stable while only progress changes.
  const source = useRef(primary);
  source.current = primary;
  useEffect(() => {
    const id = ++request.current;
    setLoading(true);
    setMarksFailed(false);
    setError("");
    setMarks([]);
    setNotes([]);
    const existing =
      book === primaryId
        ? source.current
        : useYomiriStore.getState().openTabs.find((t) => t.bookId === book)
            ?.session;
    const lease = existing ? null : borrow(book);
    void (async () => {
      const current = existing ?? (await lease?.session);
      if (id !== request.current) return;
      if (!current || current.book.id !== book || current.book.deleted_at)
        throw Error();
      setSession(current);
      try {
        const items = await listBookmarks(book);
        if (id === request.current)
          setMarks(items.filter((m) => m.book_id === book && !m.deleted_at));
      } catch {
        if (id === request.current) setMarksFailed(true);
      }
    })()
      .catch(() => {
        if (id === request.current) {
          setSession(null);
          setError(tr("Referensi tidak tersedia."));
        }
      })
      .finally(() => {
        if (id === request.current) setLoading(false);
      });
    return () => {
      request.current++;
      lease?.release();
    };
  }, [book, primaryId, retry]);
  useEffect(() => {
    if (view !== "notes") return;
    let live = true;
    setNotesStatus("loading");
    void listNotes({ book_id: book })
      .then((items) => {
        if (!live) return;
        setNotes(
          items.filter(
            (n) =>
              n.book_id === book &&
              !n.deleted_at &&
              n.content_format !== "ink_svg",
          ),
        );
        setNotesStatus("ready");
      })
      .catch(() => {
        if (live) setNotesStatus("failed");
      });
    return () => {
      live = false;
    };
  }, [view, book, retry]);
  function here() {
    return capturePoint(
      point,
      reflow,
      view === "page" && positioned.current
        ? scroll.current?.scrollTop
        : undefined,
    );
  }
  function show(next: ReferencePoint) {
    setPoint(next);
    if (next.reflow !== undefined) setReflow(next.reflow);
    setInput(String(next.index + 1));
    setView("page");
    setError("");
  }
  function go(next: ReferencePoint) {
    if (
      next.book === book &&
      (!active || next.index < 0 || next.index >= total)
    ) {
      setError(tr("Tujuan tidak ditemukan."));
      return;
    }
    if (!Number.isSafeInteger(next.index) || next.index < 0 || !next.book)
      return;
    const current = here();
    const destination = {
      ...next,
      reflow: next.reflow ?? (next.book === book && reflow),
    };
    if (sameReference(current, destination)) {
      if (view !== "page") show(destination);
      return;
    }
    if (sameReference({ ...point, reflow }, destination) && scroll.current)
      scroll.current.scrollTop = 0;
    setTrail(visit(trail, current));
    show(destination);
  }
  function step(direction: "past" | "future") {
    const n = travel(trail, here(), direction);
    if (n) {
      setTrail(n.trail);
      show(n.target);
    }
  }
  async function pin() {
    if (pinning.current || loading || marksFailed || !active) return;
    pinning.current = true;
    setSaving(true);
    const id = request.current;
    try {
      const now = new Date().toISOString();
      const mark = await createBookmark({
        id: "",
        book_id: book,
        label: tr("Referensi") + " · " + title,
        chapter_title: title,
        chapter_index: point.index,
        page: active.layout === "fixed" ? point.index + 1 : 1,
        percentage: (100 * point.index) / total,
        created_at: now,
        updated_at: now,
      });
      if (book === primary.book.id) p.onSaved(mark);
      if (id === request.current)
        setMarks((old) => [mark, ...old.filter((m) => m.id !== mark.id)]);
    } catch {
      if (id === request.current) setError(tr("Penanda gagal disimpan."));
    } finally {
      pinning.current = false;
      setSaving(false);
    }
  }
  const valid = sectionNumber(input, total);
  const inRange =
    Number.isSafeInteger(point.index) &&
    point.index >= 0 &&
    point.index < total;
  const pinned = marks.some(
    (m) =>
      m.chapter_index === point.index &&
      (active?.layout === "fixed" || m.page === 1),
  );
  const retryButton = (
    <button className="hr-btn-ghost" onClick={() => setRetry((v) => v + 1)}>
      {tr("Coba lagi")}
    </button>
  );
  return (
    <>
      {sheet && (
        <div
          aria-hidden
          className="fixed inset-0 z-40 bg-black/40"
          onClick={onClose}
        />
      )}
      <aside
        ref={panel}
        data-reference
        role={sheet ? "dialog" : "complementary"}
        aria-modal={sheet || undefined}
        aria-label={tr("Referensi")}
        className={
          "flex min-h-0 flex-col gap-2 border-[var(--hr-border)] bg-[var(--hr-surface)] p-3 text-[var(--hr-text)] " +
          (sheet
            ? "hr-safe-bottom hr-safe-x fixed inset-x-0 bottom-0 z-50 h-[78dvh] [@media(max-height:500px)]:h-[94dvh] [@media(max-height:500px)]:gap-1 overflow-y-auto rounded-t-2xl border-t"
            : "w-[40%] min-w-80 shrink-0 border-l")
        }
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Escape") {
            e.preventDefault();
            onClose();
          }
          if (e.key === "Tab" && sheet) {
            const items = panel.current?.querySelectorAll<HTMLElement>(
              "button:enabled,select:enabled,input:enabled,[tabindex='0']",
            );
            if (!items?.length) return;
            const first = items[0],
              last = items[items.length - 1];
            if (e.shiftKey && document.activeElement === first) {
              e.preventDefault();
              last.focus();
            } else if (!e.shiftKey && document.activeElement === last) {
              e.preventDefault();
              first.focus();
            }
          }
        }}
      >
        <div className="flex items-center gap-1">
          <strong className="mr-auto text-sm">{tr("Referensi")}</strong>
          <button
            className="hr-icon-btn"
            aria-label={tr("Referensi sebelumnya")}
            disabled={!trail.past.length}
            onClick={() => step("past")}
          >
            <ArrowLeft size={16} />
          </button>
          <button
            className="hr-icon-btn"
            aria-label={tr("Referensi berikutnya")}
            disabled={!trail.future.length}
            onClick={() => step("future")}
          >
            <ArrowRight size={16} />
          </button>
          <button
            ref={close}
            className="hr-icon-btn"
            aria-label={tr("Tutup referensi")}
            onClick={onClose}
          >
            <X size={17} />
          </button>
        </div>
        <select
          aria-label={tr("Buku referensi")}
          className="hr-input w-full text-sm"
          value={book}
          onChange={(e) => {
            go({ book: e.target.value, index: 0 });
          }}
        >
          <option value={primary.book.id}>{primary.book.title}</option>
          {books
            .filter(
              (b) => b.id !== primary.book.id && !b.deleted_at && b.local_path,
            )
            .map((b) => (
              <option key={b.id} value={b.id}>
                {b.title} · {b.author}
              </option>
            ))}
        </select>
        <div className="hr-segment-full">
          {(["page", "notes", "dictionary"] as const).map((k, i) => (
            <button
              key={k}
              className="hr-segment-btn text-xs"
              data-active={view === k}
              aria-pressed={view === k}
              onClick={() => {
                if (view === "page" && k !== "page") setPoint(here());
                setView(k);
              }}
            >
              {[tr("Bacaan"), tr("Catatan"), tr("Kamus")][i]}
            </button>
          ))}
        </div>
        {error && (
          <p className="text-xs" role="alert">
            {error} {retryButton}
          </p>
        )}
        {loading && !active && <p role="status">{tr("Memuat…")}</p>}
        {marksFailed && (
          <div role="alert" className="text-xs">
            {tr("Penanda tidak tersedia.")} {retryButton}
          </div>
        )}
        {active && view === "page" && (
          <>
            <form
              className="flex min-w-0 items-center gap-1 text-sm tabular-nums"
              onSubmit={(e) => {
                e.preventDefault();
                if (valid !== null) go({ book, index: valid });
              }}
            >
              <button
                type="button"
                className="hr-icon-btn"
                aria-label={tr("Bagian sebelumnya")}
                disabled={!point.index}
                onClick={() => go({ book, index: point.index - 1 })}
              >
                <ChevronLeft size={17} />
              </button>
              <input
                className="hr-input w-0 min-w-12 flex-1 text-center"
                value={input}
                aria-invalid={valid === null}
                inputMode="numeric"
                maxLength={12}
                aria-label={tr("Nomor bagian")}
                onChange={(e) => setInput(e.target.value)}
              />
              <span>/ {total}</span>
              <button className="hr-btn-ghost" disabled={valid === null}>
                {tr("Ke")}
              </button>
              <button
                type="button"
                className="hr-icon-btn"
                aria-label={tr("Bagian berikutnya")}
                disabled={point.index + 1 >= total}
                onClick={() => go({ book, index: point.index + 1 })}
              >
                <ChevronRight size={17} />
              </button>
              <button
                type="button"
                className="hr-icon-btn"
                title={tr("Sematkan sebagai penanda")}
                aria-label={tr("Sematkan sebagai penanda")}
                disabled={
                  !inRange || saving || loading || marksFailed || pinned
                }
                onClick={() => void pin()}
              >
                <Bookmark size={16} fill={pinned ? "currentColor" : "none"} />
              </button>
              <button
                type="button"
                className="hr-icon-btn"
                title={tr("Buka di pembaca")}
                aria-label={tr("Buka di pembaca")}
                disabled={!inRange || opening}
                onClick={() => {
                  if (book === primary.book.id) p.onOpen(point);
                  else {
                    setOpening(true);
                    void useYomiriStore
                      .getState()
                      .openBookAtLocation(book, {
                        chapterIndex: point.index,
                        anchor: point.anchor ?? null,
                        xpath: point.xpath,
                        noteId: point.noteId,
                      })
                      .then(() => {
                        if (useYomiriStore.getState().activeTabId === book)
                          onClose();
                        else setError(tr("Referensi tidak tersedia."));
                      })
                      .catch(() => setError(tr("Referensi tidak tersedia.")))
                      .finally(() => setOpening(false));
                  }
                }}
              >
                <ExternalLink size={16} />
              </button>
            </form>
            <div className="flex flex-wrap items-center gap-1 text-xs">
              {pdf && (
                <button
                  className="hr-pill-btn"
                  aria-pressed={reflow}
                  onClick={() =>
                    go({ book, index: point.index, reflow: !reflow })
                  }
                >
                  {reflow ? tr("Tampilkan PDF asli") : tr("Tampilkan teks")}
                </button>
              )}
              {bib && (
                <button
                  className="hr-btn-ghost"
                  onClick={() => go({ book, ...bib })}
                >
                  {tr("Daftar pustaka")}
                </button>
              )}
              {!!marks.length && (
                <select
                  className="hr-input min-w-0 flex-1"
                  aria-label={tr("Penanda")}
                  value=""
                  onChange={(e) => {
                    const mark = marks.find((m) => m.id === e.target.value);
                    if (mark)
                      go({
                        book,
                        index: mark.chapter_index,
                        xpath: mark.xpath,
                      });
                  }}
                >
                  <option value="" disabled>
                    {tr("Penanda")}
                  </option>
                  {marks.map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.chapter_index + 1} · {m.label}
                    </option>
                  ))}
                </select>
              )}
            </div>
          </>
        )}
        <div
          key={view}
          ref={scroll}
          tabIndex={0}
          className="min-h-24 flex-1 overflow-auto overscroll-contain rounded-xl bg-[var(--hr-bg)] p-3 text-[15px]"
        >
          {view === "dictionary" ? (
            <Dictionary />
          ) : view === "notes" ? (
            notesStatus === "loading" ? (
              <p role="status">{tr("Memuat…")}</p>
            ) : notesStatus === "failed" ? (
              <div role="alert">
                {tr("Catatan tidak tersedia.")} {retryButton}
              </div>
            ) : notes.length ? (
              notes.map((n) => (
                <button
                  key={n.id}
                  className="block w-full border-b border-[var(--hr-border)] py-3 text-left text-sm [overflow-wrap:anywhere]"
                  onClick={() => {
                    let noteAnchor: ReferencePoint["noteAnchor"];
                    if (active?.layout !== "fixed") {
                      try {
                        noteAnchor = JSON.parse(n.range_json);
                      } catch {
                        noteAnchor = undefined;
                      }
                    }
                    go({
                      book,
                      index: n.chapter_index,
                      noteId: n.id,
                      noteAnchor,
                    });
                  }}
                >
                  <strong>{n.chapter_title}</strong>
                  <p>{n.quote_text}</p>
                  <p>{n.note_content}</p>
                </button>
              ))
            ) : (
              <p className="text-xs">{tr("Belum ada catatan.")}</p>
            )
          ) : (
            active && (
              <Page
                point={point}
                session={active}
                origin={origin}
                reflow={reflow}
                onImage={p.onImage}
                go={go}
                scroll={scroll}
                positioned={positioned}
              />
            )
          )}
        </div>
      </aside>
    </>
  );
}
