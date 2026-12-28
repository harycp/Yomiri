import { UndoNote } from "../reader/UndoNote";
import { tr } from "../../lib/i18n";
import { useCallback, useEffect, useMemo, useState } from "react";
import {
  BookOpen,
  Bookmark as BookmarkIcon,
  Copy,
  Download,
  ExternalLink,
  FolderSync,
  Highlighter,
  Image as ImageIcon,
  Layers,
  MessageSquare,
  Palette,
  Search,
  Tag,
  Trash2,
  Upload,
} from "lucide-react";
import {
  type Book,
  type Bookmark,
  type HighlightStyle,
  type Note,
  type NoteFilter,
  buildYomiriUrl,
  deleteBookmark,
  deleteNote,
  exportAnnotations,
  exportNotesToAnki,
  listBookmarks,
  listNoteTags,
  listNotes,
  pickAndImportAnnotations,
  syncObsidianNow,
  upsertNote,
} from "../../lib/tauri";
import { NoteEditorDrawer } from "../reader/NoteEditorDrawer";
import { type QuoteCardData, QuoteCardModal } from "./QuoteCardModal";

interface NotesWorkspaceProps {
  books: Book[];
  protocolOrigin?: string;
  globalTags: string[];
  onAddGlobalTag: (tag: string) => void;
  onJumpToLocation: (
    bookId: string,
    target: {
      chapterIndex: number;
      page?: number;
      noteId?: string;
      xpath?: string | null;
    },
  ) => void;
  onStatus: (msg: string) => void;
}

type HubTab = "all" | "notes" | "highlights" | "bookmarks";

const COLOR_FILTER_SWATCHES = [
  "#FEF3CD",
  "#D4EDDA",
  "#D1ECF1",
  "#F8D7DA",
  "#E2D9F3",
  "#E5C07B",
  "#2EFF2E",
  "#C9A15A",
  "#E06C75",
];

function formatNoteAsMarkdown(note: Note, book?: Book): string {
  const lines: string[] = [];
  if (note.quote_text.trim()) {
    lines.push(`> ${note.quote_text.trim().replace(/\n/g, "\n> ")}`);
    lines.push("");
  }
  if (note.note_content.trim()) {
    lines.push(note.note_content.trim());
    lines.push("");
  }
  const meta = [
    book?.title ?? tr("Buku"),
    note.chapter_title || undefined,
    `${note.percentage.toFixed(1)}%`,
  ].filter(Boolean);
  lines.push(`— *${meta.join(" · ")}*`);
  if (note.tags.length > 0) {
    lines.push(note.tags.map((t) => `#${t}`).join(" "));
  }
  return lines.join("\n");
}

export function NotesWorkspace({
  books,
  protocolOrigin = "http://yomiri.localhost",
  globalTags,
  onAddGlobalTag,
  onJumpToLocation,
  onStatus,
}: NotesWorkspaceProps) {
  const [tab, setTab] = useState<HubTab>("all");
  const [selectedBookId, setSelectedBookId] = useState<string>("");
  const [selectedTags, setSelectedTags] = useState<string[]>([]);
  const [selectedStyle, setSelectedStyle] = useState<HighlightStyle | "">("");
  const [selectedColor, setSelectedColor] = useState<string>("");
  const [sortBy, setSortBy] =
    useState<NonNullable<NoteFilter["sort_by"]>>("date_desc");
  const [query, setQuery] = useState("");

  const [allMatchingNotes, setAllMatchingNotes] = useState<Note[]>([]);
  const [bookmarks, setBookmarks] = useState<Bookmark[]>([]);
  const [discoveredTags, setDiscoveredTags] = useState<string[]>([]);
  const [loading, setLoading] = useState(false);

  const [deletedNote, setDeletedNote] = useState<Note | null>(null);
  const [editingNote, setEditingNote] = useState<Note | null>(null);
  const [quoteCard, setQuoteCard] = useState<QuoteCardData | null>(null);
  const [exportOpen, setExportOpen] = useState(false);
  const [exportFormat, setExportFormat] = useState<
    "md" | "csv" | "json" | "txt" | "html" | "pdf"
  >("md");
  const [bundleZip, setBundleZip] = useState(false);

  const booksById = useMemo(() => {
    const map: Record<string, Book> = {};
    for (const b of books) map[b.id] = b;
    return map;
  }, [books]);

  const allTags = useMemo(
    () => Array.from(new Set([...globalTags, ...discoveredTags])).sort(),
    [globalTags, discoveredTags],
  );

  // Fetch all notes matching search/book/tags/style/color so tab counters (Semua/Catatan/Sorotan) are always exact!
  const loadData = useCallback(async () => {
    setLoading(true);
    try {
      const [fetchedNotes, fetchedBookmarks, tags] = await Promise.all([
        listNotes({
          book_id: selectedBookId || null,
          kind: "all",
          tags: selectedTags,
          highlight_style: selectedStyle || null,
          color_hex: selectedColor || null,
          query: query.trim() || null,
          sort_by: sortBy,
        }),
        listBookmarks(selectedBookId || null),
        listNoteTags(),
      ]);
      setAllMatchingNotes(fetchedNotes);
      setBookmarks(fetchedBookmarks);
      setDiscoveredTags(tags);
    } finally {
      setLoading(false);
    }
  }, [
    query,
    selectedBookId,
    selectedColor,
    selectedStyle,
    selectedTags,
    sortBy,
  ]);

  useEffect(() => {
    const t = window.setTimeout(() => void loadData(), 160);
    return () => window.clearTimeout(t);
  }, [loadData]);

  const notesWithContent = useMemo(
    () => allMatchingNotes.filter((n) => n.note_content.trim().length > 0),
    [allMatchingNotes],
  );
  const highlightsOnly = useMemo(
    () => allMatchingNotes.filter((n) => n.note_content.trim().length === 0),
    [allMatchingNotes],
  );
  const visibleNotes = useMemo(() => {
    if (tab === "notes") return notesWithContent;
    if (tab === "highlights") return highlightsOnly;
    return allMatchingNotes;
  }, [allMatchingNotes, highlightsOnly, notesWithContent, tab]);

  const colorOptions = useMemo(() => {
    const set = new Set<string>(
      COLOR_FILTER_SWATCHES.map((c) => c.toUpperCase()),
    );
    for (const n of allMatchingNotes) {
      if (n.color_hex) set.add(n.color_hex.toUpperCase());
    }
    return Array.from(set);
  }, [allMatchingNotes]);

  const filteredBookmarks = useMemo(() => {
    const q = query.trim().toLowerCase();
    return bookmarks.filter((bm) => {
      if (!q) return true;
      return (
        bm.label.toLowerCase().includes(q) ||
        bm.chapter_title.toLowerCase().includes(q) ||
        (booksById[bm.book_id]?.title.toLowerCase().includes(q) ?? false)
      );
    });
  }, [bookmarks, booksById, query]);

  const resolveCoverUrl = (book?: Book): string | null => {
    if (!book?.cover_hash) return null;
    return buildYomiriUrl(protocolOrigin, `cover/${book.id}`);
  };

  const handleSaveNote = async (updated: Note) => {
    await upsertNote(updated);
    onStatus(tr("Catatan berhasil diperbarui."));
    await loadData();
  };

  const handleDeleteNote = async (noteId: string) => {
    await deleteNote(noteId);
    setDeletedNote(editingNote);
    onStatus(tr("Catatan dihapus."));
    await loadData();
  };

  const handleDeleteBookmark = async (bookmarkId: string) => {
    await deleteBookmark(bookmarkId);
    onStatus(tr("Bookmark dihapus."));
    await loadData();
  };

  const handleExport = async () => {
    const count = await exportAnnotations(
      exportFormat,
      selectedBookId || null,
      bundleZip,
    );
    setExportOpen(false);
    if (count !== null) {
      onStatus(
        tr(
          "{0} catatan diekspor sebagai {1}.",
          count,
          bundleZip ? "ZIP" : exportFormat.toUpperCase(),
        ),
      );
    }
  };

  const handleImport = async () => {
    const report = await pickAndImportAnnotations();
    if (!report) return;
    onStatus(
      tr(
        "Impor selesai: {0} catatan masuk, {1} duplikat dilewati.",
        report.imported_notes,
        report.skipped_duplicates,
      ),
    );
    await loadData();
  };

  const toggleTagFilter = (tag: string) => {
    setSelectedTags((prev) =>
      prev.includes(tag) ? prev.filter((t) => t !== tag) : [...prev, tag],
    );
  };

  return (
    <div className="flex h-full min-h-0 flex-1 overflow-hidden">
      <div className="hr-list-workspace flex min-w-0 flex-1 flex-col overflow-hidden">
        {/* Clean Top Header */}
        <div className="flex flex-wrap items-center justify-between gap-2.5 px-4 pt-3 pb-2.5 sm:gap-3 sm:px-7 sm:pt-5 sm:pb-3">
          <div className="hr-segment flex-wrap">
            {(
              [
                {
                  id: "all",
                  label: tr("Semua ({0})", allMatchingNotes.length),
                  icon: <Highlighter className="h-3.5 w-3.5" />,
                },
                {
                  id: "notes",
                  label: tr("Catatan ({0})", notesWithContent.length),
                  icon: <MessageSquare className="h-3.5 w-3.5" />,
                },
                {
                  id: "highlights",
                  label: tr("Sorotan ({0})", highlightsOnly.length),
                  icon: <Highlighter className="h-3.5 w-3.5" />,
                },
                {
                  id: "bookmarks",
                  label: tr("Bookmark ({0})", filteredBookmarks.length),
                  icon: <BookmarkIcon className="h-3.5 w-3.5" />,
                },
              ] as { id: HubTab; label: string; icon: React.ReactNode }[]
            ).map((t) => (
              <button
                key={t.id}
                type="button"
                onClick={() => setTab(t.id)}
                className="hr-segment-btn tabular-nums"
                data-active={tab === t.id}
              >
                {t.icon}
                <span>{t.label}</span>
              </button>
            ))}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => {
                void syncObsidianNow(selectedBookId || null)
                  .then((rep) =>
                    onStatus(
                      tr(
                        "Disimpan ke folder catatan: {0} berkas ({1} catatan).",
                        rep.files_written,
                        rep.notes_exported,
                      ),
                    ),
                  )
                  .catch((err) => onStatus(String(err)));
              }}
              className="hr-pill-btn"
              title={tr("Simpan catatan ke folder catatan lokal (Obsidian)")}
            >
              <FolderSync className="h-3.5 w-3.5" />
              <span>Obsidian</span>
            </button>
            <button
              type="button"
              onClick={() => {
                void exportNotesToAnki(selectedBookId || null, null)
                  .then((rep) =>
                    onStatus(
                      tr(
                        "Terkirim ke Anki ({0}): {1} kartu baru, {2} sudah ada.",
                        rep.deck_name,
                        rep.added,
                        rep.skipped_duplicates,
                      ),
                    ),
                  )
                  .catch((err) => onStatus(String(err)));
              }}
              className="hr-pill-btn"
              title={tr("Kirim catatan ke aplikasi Anki lokal")}
            >
              <Layers className="h-3.5 w-3.5" />
              <span>{tr("Anki")}</span>
            </button>
            <button
              type="button"
              onClick={() => void handleImport()}
              className="hr-pill-btn"
              style={{ color: "var(--hr-text)" }}
            >
              <Upload className="h-3.5 w-3.5" />
              <span>{tr("Impor catatan")}</span>
            </button>
            <button
              type="button"
              onClick={() => setExportOpen((v) => !v)}
              className="hr-btn-primary-sm"
            >
              <Download className="h-3.5 w-3.5" />
              <span>{tr("Ekspor")}</span>
            </button>
          </div>
        </div>

        {/* Collapsible Export Card */}
        {exportOpen && (
          <div className="hr-card mx-7 mb-3 flex flex-wrap items-center justify-between gap-3 rounded-2xl px-4 py-3 text-xs">
            <div className="flex flex-wrap items-center gap-2.5">
              <span
                className="text-xs font-medium"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {tr("Format ekspor")}
              </span>
              <div className="hr-segment">
                {(["md", "pdf", "html", "json", "csv", "txt"] as const).map(
                  (fmt) => (
                    <button
                      key={fmt}
                      type="button"
                      onClick={() => setExportFormat(fmt)}
                      className="hr-segment-btn uppercase"
                      data-active={exportFormat === fmt}
                    >
                      {fmt}
                    </button>
                  ),
                )}
              </div>
              {!selectedBookId && (
                <div className="ml-1 flex items-center gap-2 text-xs">
                  <button
                    type="button"
                    role="switch"
                    aria-checked={bundleZip}
                    aria-label={tr("Satukan ZIP per buku")}
                    onClick={() => setBundleZip((v) => !v)}
                    className="hr-switch"
                  >
                    <span className="hr-switch-thumb" />
                  </button>
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    {tr("Satukan ZIP per buku")}
                  </span>
                </div>
              )}
            </div>
            <button
              type="button"
              onClick={() => void handleExport()}
              className="hr-btn-primary-sm"
            >
              {tr("Simpan Sekarang")}
            </button>
          </div>
        )}

        {/* Pill Search & Filters */}
        <div className="flex flex-wrap items-center gap-2 px-4 pb-3 text-xs sm:px-7">
          <label
            className="flex h-9 min-w-[160px] flex-1 items-center gap-2 rounded-full px-3.5"
            style={{ backgroundColor: "var(--hr-surface)" }}
          >
            <Search
              className="h-4 w-4 shrink-0"
              style={{ color: "var(--hr-text-faint)" }}
            />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={tr("Cari kutipan, catatan, atau bab…")}
              className="w-full bg-transparent text-[13px] outline-none placeholder:text-[var(--hr-text-faint)]"
              style={{ color: "var(--hr-text)" }}
            />
          </label>

          <select
            value={selectedBookId}
            onChange={(e) => setSelectedBookId(e.target.value)}
            className="hr-select h-9 max-w-56 rounded-full px-3.5 text-xs"
          >
            <option value="">{tr("Semua Buku ({0})", books.length)}</option>
            {books.map((b) => (
              <option key={b.id} value={b.id}>
                {b.title}
              </option>
            ))}
          </select>

          {tab !== "bookmarks" && (
            <>
              <select
                value={selectedStyle}
                onChange={(e) =>
                  setSelectedStyle(e.target.value as HighlightStyle | "")
                }
                className="hr-select h-9 rounded-full px-3.5 text-xs"
              >
                <option value="">{tr("Semua Gaya")}</option>
                <option value="background">{tr("Sorotan")}</option>
                <option value="underline">{tr("Garis Bawah")}</option>
                <option value="wavy">{tr("Gelombang")}</option>
                <option value="strikethrough">{tr("Coret")}</option>
              </select>

              <select
                value={sortBy}
                onChange={(e) =>
                  setSortBy(
                    e.target.value as NonNullable<NoteFilter["sort_by"]>,
                  )
                }
                className="hr-select h-9 rounded-full px-3.5 text-xs"
              >
                <option value="date_desc">{tr("Terbaru")}</option>
                <option value="date_asc">{tr("Terlama")}</option>
                <option value="progress_asc">{tr("Bab (Awal → Akhir)")}</option>
                <option value="progress_desc">
                  {tr("Bab (Akhir → Awal)")}
                </option>
              </select>
            </>
          )}
        </div>

        {/* Color Swatch + Multi-Tag Filter Pills */}
        {tab !== "bookmarks" && (
          <div className="flex flex-wrap items-center gap-x-4 gap-y-2 px-4 pb-3 text-xs sm:gap-x-5 sm:px-7">
            <div className="flex items-center gap-2">
              <Palette
                className="h-3.5 w-3.5"
                style={{ color: "var(--hr-text-faint)" }}
              />
              <div className="flex items-center gap-1.5">
                {colorOptions.slice(0, 10).map((hex) => {
                  const active =
                    selectedColor.toUpperCase() === hex.toUpperCase();
                  return (
                    <button
                      key={hex}
                      type="button"
                      title={tr("Filter warna {0}", hex)}
                      onClick={() => setSelectedColor(active ? "" : hex)}
                      className="h-4 w-4 rounded-full transition-transform hover:scale-110"
                      style={{
                        backgroundColor: hex,
                        boxShadow: active
                          ? "0 0 0 2px var(--hr-bg), 0 0 0 3.5px var(--hr-text)"
                          : "inset 0 0 0 1px var(--hr-border)",
                      }}
                    />
                  );
                })}
              </div>
              {selectedColor && (
                <button
                  type="button"
                  onClick={() => setSelectedColor("")}
                  className="text-[11px] hover:underline"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Reset
                </button>
              )}
            </div>

            {allTags.length > 0 && (
              <div className="flex flex-wrap items-center gap-1.5">
                <Tag
                  className="h-3.5 w-3.5"
                  style={{ color: "var(--hr-text-faint)" }}
                />
                {allTags.map((tag) => {
                  const active = selectedTags.includes(tag);
                  return (
                    <button
                      key={tag}
                      type="button"
                      onClick={() => toggleTagFilter(tag)}
                      className="hr-pill-btn h-6 px-2.5 text-[11px]"
                      data-active={active}
                    >
                      #{tag}
                    </button>
                  );
                })}
                {selectedTags.length > 0 && (
                  <button
                    type="button"
                    onClick={() => setSelectedTags([])}
                    className="ml-1 text-[11px] hover:underline"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    Reset
                  </button>
                )}
              </div>
            )}
          </div>
        )}

        {/* Content List / Grid */}
        <div className="hr-list-content flex-1 overflow-y-auto px-4 pt-1 pb-6 sm:px-7 sm:pb-8">
          {loading ? (
            <div
              className="py-14 text-center text-xs"
              style={{ color: "var(--hr-text-muted)" }}
            >
              {tr("Memuat catatan…")}
            </div>
          ) : tab === "bookmarks" ? (
            filteredBookmarks.length === 0 ? (
              <div
                className="py-16 text-center text-sm"
                style={{ color: "var(--hr-text-faint)" }}
              >
                {tr("Belum ada bookmark yang tersimpan.")}
              </div>
            ) : (
              <div className="mx-auto flex max-w-4xl flex-col gap-2.5">
                {filteredBookmarks.map((bm) => {
                  const book = booksById[bm.book_id];
                  return (
                    <div
                      key={bm.id}
                      className="hr-card flex items-center justify-between gap-4 rounded-2xl px-4 py-3.5 text-xs"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <BookmarkIcon
                            className="h-4 w-4 shrink-0"
                            style={{ color: "var(--hr-amber)" }}
                          />
                          <span className="truncate text-[13px] font-semibold">
                            {bm.label || bm.chapter_title}
                          </span>
                        </div>
                        <div
                          className="mt-1 truncate text-xs tabular-nums"
                          style={{ color: "var(--hr-text-muted)" }}
                        >
                          {book?.title ?? tr("Buku")} • {bm.chapter_title} •{" "}
                          {bm.percentage.toFixed(1)}%
                        </div>
                      </div>
                      <div className="flex items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() =>
                            onJumpToLocation(bm.book_id, {
                              chapterIndex: bm.chapter_index,
                              page: bm.page,
                              xpath: bm.xpath,
                            })
                          }
                          className="hr-pill-btn"
                          style={{
                            backgroundColor: "var(--hr-bg)",
                            color: "var(--hr-text)",
                          }}
                        >
                          <ExternalLink className="h-3.5 w-3.5" />
                          <span>{tr("Buka")}</span>
                        </button>
                        <button
                          type="button"
                          onClick={() => void handleDeleteBookmark(bm.id)}
                          title={tr("Hapus bookmark")}
                          className="hr-icon-btn"
                          style={{ color: "var(--hr-red)" }}
                        >
                          <Trash2 className="h-4 w-4" />
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            )
          ) : visibleNotes.length === 0 ? (
            <div
              className="py-16 text-center text-sm"
              style={{ color: "var(--hr-text-faint)" }}
            >
              {tr(
                "Belum ada sorotan atau catatan yang cocok dengan filter ini.",
              )}
            </div>
          ) : (
            <div className="mx-auto grid max-w-5xl grid-cols-1 gap-4 md:grid-cols-2">
              {visibleNotes.map((note) => {
                const book = booksById[note.book_id];
                const isSelected = editingNote?.id === note.id;
                return (
                  <div
                    key={note.id}
                    className="hr-card flex flex-col justify-between rounded-2xl p-4 text-xs transition-colors"
                    style={{
                      boxShadow: isSelected
                        ? "0 0 0 1.5px var(--hr-text)"
                        : undefined,
                    }}
                  >
                    <div>
                      <div className="mb-2.5 flex items-center justify-between gap-2 text-[11px]">
                        <span
                          className="flex min-w-0 items-center gap-1.5 truncate font-semibold"
                          style={{ color: "var(--hr-text)" }}
                        >
                          <BookOpen
                            className="h-3.5 w-3.5 shrink-0"
                            style={{ color: "var(--hr-text-muted)" }}
                          />
                          <span className="truncate">
                            {book?.title ?? tr("Buku")}
                          </span>
                        </span>
                        <span
                          className="shrink-0 tabular-nums"
                          style={{ color: "var(--hr-text-faint)" }}
                        >
                          {note.percentage.toFixed(1)}%
                        </span>
                      </div>

                      <blockquote
                        className="rounded-xl px-3 py-2 text-[13px] leading-relaxed"
                        style={{
                          backgroundColor: "var(--hr-bg)",
                          borderLeft: `3px solid ${note.color_hex}`,
                        }}
                      >
                        “{note.quote_text}”
                      </blockquote>

                      {note.note_content.trim() && (
                        <p
                          className="mt-2.5 line-clamp-4 whitespace-pre-wrap text-[13px] leading-relaxed"
                          style={{ color: "var(--hr-text)" }}
                        >
                          {note.note_content}
                        </p>
                      )}

                      {note.tags.length > 0 && (
                        <div className="mt-2.5 flex flex-wrap gap-1.5">
                          {note.tags.map((t) => (
                            <span
                              key={t}
                              className="rounded-full px-2.5 py-0.5 text-[11px]"
                              style={{
                                backgroundColor: "var(--hr-bg)",
                                color: "var(--hr-text-muted)",
                              }}
                            >
                              #{t}
                            </span>
                          ))}
                        </div>
                      )}
                    </div>

                    <div
                      className="mt-3.5 flex items-center justify-between border-t pt-2.5 text-[11px]"
                      style={{ borderColor: "var(--hr-border-subtle)" }}
                    >
                      <span
                        className="truncate pr-2"
                        style={{ color: "var(--hr-text-faint)" }}
                      >
                        {note.chapter_title}
                      </span>
                      <div className="flex shrink-0 items-center gap-1">
                        <button
                          type="button"
                          onClick={() => {
                            void navigator.clipboard.writeText(
                              formatNoteAsMarkdown(note, book),
                            );
                            onStatus(tr("Catatan disalin."));
                          }}
                          title={tr("Salin catatan")}
                          className="hr-icon-btn"
                          style={{ width: 28, height: 28 }}
                        >
                          <Copy className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => setEditingNote(note)}
                          className="hr-btn-ghost h-7 px-2.5"
                          style={{ color: "var(--hr-text)" }}
                        >
                          Edit
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            setQuoteCard({
                              quote: note.quote_text,
                              noteContent: note.note_content,
                              bookTitle: book?.title ?? tr("Buku"),
                              bookAuthor: book?.author ?? "",
                              chapterTitle: note.chapter_title,
                              percentage: note.percentage,
                              coverUrl: resolveCoverUrl(book),
                            })
                          }
                          title={tr("Kartu Kutipan")}
                          className="hr-icon-btn"
                          style={{ width: 28, height: 28 }}
                        >
                          <ImageIcon className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            onJumpToLocation(note.book_id, {
                              chapterIndex: note.chapter_index,
                              noteId: note.id,
                            })
                          }
                          title={tr("Buka di Buku")}
                          className="hr-pill-btn h-7 px-2.5 text-[11px]"
                          style={{
                            backgroundColor: "var(--hr-bg)",
                            color: "var(--hr-text)",
                          }}
                        >
                          <ExternalLink className="h-3 w-3" />
                          <span>{tr("Buka")}</span>
                        </button>
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>

      {deletedNote && <UndoNote key={deletedNote.id} note={deletedNote} restore={handleSaveNote} dismiss={() => setDeletedNote(null)} />}
      {/* Inline Right Note Editor Drawer */}
      {editingNote && (
        <NoteEditorDrawer key={editingNote.id}
          note={editingNote}
          availableTags={allTags}
          onSave={handleSaveNote}
          onDelete={handleDeleteNote}
          onAddGlobalTag={onAddGlobalTag}
          onOpenQuoteCard={(n) => {
            const book = booksById[n.book_id];
            setQuoteCard({
              quote: n.quote_text,
              noteContent: n.note_content,
              bookTitle: book?.title ?? tr("Buku"),
              bookAuthor: book?.author ?? "",
              chapterTitle: n.chapter_title,
              percentage: n.percentage,
              coverUrl: resolveCoverUrl(book),
            });
          }}
          onClose={() => setEditingNote(null)}
        />
      )}

      {quoteCard && (
        <QuoteCardModal
          data={quoteCard}
          onClose={() => setQuoteCard(null)}
          onStatus={onStatus}
        />
      )}
    </div>
  );
}
