import { countLabel, tr } from "../../lib/i18n";
import { useCallback, useEffect, useState, useRef } from "react";
import {
  BookMarked,
  BookOpen,
  Copy,
  Edit3,
  Layers,
  Loader2,
  Search,
  Trash2,
  X,
} from "lucide-react";
import {
  type Book,
  type VocabWordWithBook,
  type VocabExample,
  vocabExamples,
  deleteVocabWord,
  exportVocabToAnki,
  listVocabWords,
  upsertVocabWord,
} from "../../lib/tauri";

interface VocabWorkspaceProps {
  books: Book[];
  onOpenBook: (bookId: string, example?: VocabExample) => void;
  onStatus: (msg: string) => void;
}

export function VocabWorkspace({
  books,
  onOpenBook,
  onStatus,
}: VocabWorkspaceProps) {
  const [examples, setExamples] = useState<{
    id: string;
    rows: VocabExample[];
  } | null>(null);
  const [items, setItems] = useState<VocabWordWithBook[]>([]);
  const [loading, setLoading] = useState(true);
  const [search, setSearch] = useState("");
  const [bookFilter, setBookFilter] = useState<string>("");
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editDef, setEditDef] = useState("");
  const [exportingAnki, setExportingAnki] = useState(false);

  const listRequest = useRef(0);
  const examplesRequest = useRef(0);
  const [mutating, setMutating] = useState(false);
  const [revision, reload] = useState(0);

  const load = useCallback(async () => {
    const token = ++listRequest.current;
    setLoading(true);
    try {
      const list = await listVocabWords({
        book_id: bookFilter || null,
        search: search.trim() || null,
        limit: 500,
      });
      if (token === listRequest.current) setItems(list);
    } catch {
      if (token !== listRequest.current) return;
      setItems([]);
      onStatus(tr("Gagal memuat daftar kosakata."));
    } finally {
      if (token === listRequest.current) setLoading(false);
    }
  }, [bookFilter, onStatus, search]);

  useEffect(() => {
    const t = window.setTimeout(() => void load(), 160);
    return () => {
      listRequest.current++;
      examplesRequest.current++;
      window.clearTimeout(t);
    };
  }, [load, revision]);

  const handleSaveEdit = async (item: VocabWordWithBook) => {
    if (mutating) return;
    setMutating(true);
    try {
      await upsertVocabWord({
        id: item.id,
        bookId: item.book_id,
        word: item.word,
        sentence: item.sentence,
        definition: editDef,
        chapterTitle: item.chapter_title,
      });
      setEditingId(null);
      onStatus(tr('Arti kata "{0}" diperbarui.', item.word));
      reload((n) => n + 1);
    } catch {
      onStatus(tr("Gagal menyimpan perubahan arti kata."));
    } finally {
      setMutating(false);
    }
  };

  const handleDelete = async (item: VocabWordWithBook) => {
    if (mutating) return;
    setMutating(true);
    try {
      await deleteVocabWord(item.id);
      listRequest.current++;
      examplesRequest.current++;
      setExamples((old) => (old?.id === item.id ? null : old));
      setEditingId((old) => (old === item.id ? null : old));
      reload((n) => n + 1);
      setItems((prev) => prev.filter((x) => x.id !== item.id));
      onStatus(tr('"{0}" dihapus dari Kosakata.', item.word));
    } catch {
      onStatus(tr("Gagal menghapus kata."));
    } finally {
      setMutating(false);
    }
  };

  const handleSendToAnki = async () => {
    if (exportingAnki || items.length === 0) return;
    setExportingAnki(true);
    try {
      const rep = await exportVocabToAnki(bookFilter || null);
      onStatus(
        tr(
          "Terkirim ke Anki ({0}): {1} baru, {2} sudah ada.",
          rep.deck_name,
          rep.added,
          rep.skipped_duplicates,
        ),
      );
    } catch (err) {
      onStatus(String(err));
    } finally {
      setExportingAnki(false);
    }
  };

  return (
    <div className="hr-list-workspace mx-auto flex h-full min-h-0 w-full max-w-5xl flex-col px-4 py-4 sm:px-6 sm:py-6">
      {/* Header */}
      <div className="mb-5 flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-[20px] font-semibold">{tr("Kosakata")}</h1>
          <p
            className="mt-0.5 hidden text-[13px] md:block"
            style={{ color: "var(--hr-text-muted)" }}
          >
            {tr("Kata dan istilah yang Anda simpan saat membaca buku")}
          </p>
        </div>

        {items.length > 0 && (
          <button
            type="button"
            disabled={exportingAnki || items.length === 0}
            onClick={() => void handleSendToAnki()}
            className="hr-pill-btn disabled:opacity-45"
            title={tr("Kirim daftar kosakata ini ke aplikasi Anki")}
          >
            {exportingAnki ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Layers className="h-3.5 w-3.5" />
            )}
            <span>{tr("Kirim ke Anki")}</span>
          </button>
        )}
      </div>

      {/* Filter bar */}
      <div className="mb-5 flex flex-wrap items-center gap-3">
        <div
          className="flex h-9 min-w-[160px] flex-1 items-center gap-2 rounded-full px-3.5"
          style={{ backgroundColor: "var(--hr-surface)" }}
        >
          <Search
            className="h-4 w-4 shrink-0"
            style={{ color: "var(--hr-text-muted)" }}
          />
          <input
            type="text"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={tr("Cari kata, kalimat, atau arti…")}
            className="w-full bg-transparent text-[13px] outline-none"
            style={{ color: "var(--hr-text)" }}
          />
          {search && (
            <button
              type="button"
              onClick={() => setSearch("")}
              className="hr-icon-btn"
              style={{ width: 24, height: 24 }}
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
        </div>

        <select
          value={bookFilter}
          onChange={(e) => setBookFilter(e.target.value)}
          className="hr-select h-9 w-full max-w-full px-3 text-[13px] sm:w-auto sm:max-w-[240px]"
        >
          <option value="">{tr("Semua buku")}</option>
          {books.map((b) => (
            <option key={b.id} value={b.id}>
              {b.title}
            </option>
          ))}
        </select>

        <span
          className="text-[12px] tabular-nums"
          style={{ color: "var(--hr-text-muted)" }}
        >
          {countLabel("kata", items.length)}
        </span>
      </div>

      {/* List */}
      <div className="hr-list-content flex-1 overflow-y-auto pr-1">
        {loading ? (
          <div
            className="flex items-center justify-center gap-2 py-16 text-[13px]"
            style={{ color: "var(--hr-text-muted)" }}
          >
            <Loader2 className="h-4 w-4 animate-spin" />
            <span>{tr("Memuat kosakata…")}</span>
          </div>
        ) : items.length === 0 ? (
          <div className="flex flex-col items-center justify-center py-20 text-center">
            <BookMarked
              className="mb-3 h-10 w-10"
              style={{ color: "var(--hr-text-faint)" }}
            />
            <div className="text-[15px] font-semibold">
              {tr("Belum ada kosakata tersimpan")}
            </div>
            <p
              className="mt-1 max-w-sm text-[13px]"
              style={{ color: "var(--hr-text-muted)" }}
            >
              {tr("Sorot kata saat membaca buku, lalu pilih")}{" "}
              <strong>{tr("Cari arti")}</strong>{" "}
              {tr(
                "untuk melihat definisi kamus lokal dan menyimpannya di sini.",
              )}
            </p>
          </div>
        ) : (
          <div className="space-y-3 pb-10">
            {items.map((item) => {
              const isEditing = editingId === item.id;
              return (
                <article
                  key={item.id}
                  className="hr-card space-y-2 rounded-2xl p-4 [overflow-wrap:anywhere]"
                >
                  <div className="flex items-start justify-between gap-3">
                    <div className="min-w-0">
                      <h2 className="text-[16px] font-semibold">{item.word}</h2>
                      <div
                        className="mt-0.5 flex flex-wrap items-center gap-1.5 text-[12px]"
                        style={{ color: "var(--hr-text-muted)" }}
                      >
                        <button
                          type="button"
                          onClick={() => onOpenBook(item.book_id)}
                          className="inline-flex min-w-0 items-center gap-1 text-left hover:underline"
                        >
                          <BookOpen className="h-3 w-3" />
                          <span>{item.book_title}</span>
                        </button>
                        {item.chapter_title && (
                          <span>· {item.chapter_title}</span>
                        )}
                      </div>
                    </div>

                    <div className="flex items-center gap-1">
                      <button
                        type="button"
                        onClick={() => {
                          void navigator.clipboard.writeText(
                            `${item.word}${item.definition ? ` — ${item.definition}` : ""}`,
                          );
                          onStatus(tr("Kata disalin."));
                        }}
                        className="hr-icon-btn"
                        style={{ width: 30, height: 30 }}
                        title={tr("Salin")}
                      >
                        <Copy className="h-3.5 w-3.5" />
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setEditingId(item.id);
                          setEditDef(item.definition ?? "");
                        }}
                        className="hr-icon-btn"
                        style={{ width: 30, height: 30 }}
                        disabled={mutating}
                        title={tr("Ubah arti")}
                      >
                        <Edit3 className="h-3.5 w-3.5" />
                      </button>
                      <button
                        type="button"
                        disabled={mutating}
                        onClick={() => void handleDelete(item)}
                        className="hr-icon-btn"
                        style={{
                          width: 30,
                          height: 30,
                          color: "var(--hr-red)",
                        }}
                        title={tr("Hapus")}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>

                  {isEditing ? (
                    <div className="space-y-2 pt-1">
                      <textarea
                        rows={3}
                        disabled={mutating}
                        value={editDef}
                        onChange={(e) => setEditDef(e.target.value)}
                        placeholder={tr("Tulis arti atau catatan kata…")}
                        className="hr-input w-full p-2.5 text-[13px]"
                      />
                      <div className="flex justify-end gap-2">
                        <button
                          type="button"
                          disabled={mutating}
                          onClick={() => setEditingId(null)}
                          className="hr-pill-btn"
                        >
                          {tr("Batal")}
                        </button>
                        <button
                          type="button"
                          disabled={mutating}
                          onClick={() => void handleSaveEdit(item)}
                          className="hr-btn-primary-sm"
                        >
                          {tr("Simpan")}
                        </button>
                      </div>
                    </div>
                  ) : (
                    item.definition && (
                      <p className="text-[13px] leading-relaxed">
                        {item.definition}
                      </p>
                    )
                  )}

                  <button
                    className="hr-btn-ghost"
                    onClick={async () => {
                      const token = ++examplesRequest.current;
                      if (examples?.id === item.id) {
                        setExamples(null);
                        return;
                      }
                      try {
                        const rows = await vocabExamples(item.id);
                        if (token === examplesRequest.current)
                          setExamples({ id: item.id, rows });
                      } catch {
                        if (token === examplesRequest.current)
                          onStatus(tr("Contoh tidak tersedia."));
                      }
                    }}
                  >
                    {tr("Contoh dan lokasi")}
                  </button>
                  {examples?.id === item.id && (
                    <div className="space-y-2">
                      {!examples.rows.length && (
                        <p>{tr("Belum ada lokasi tersimpan.")}</p>
                      )}
                      {examples.rows.map((row, i) => (
                        <button
                          key={i}
                          className="hr-card-inset block w-full p-3 text-left text-xs"
                          onClick={() => onOpenBook(item.book_id, row)}
                        >
                          <strong>{tr("Bagian {0}", row.chapter + 1)}</strong> ·{" "}
                          {row.sentence}
                        </button>
                      ))}
                    </div>
                  )}
                  {item.sentence && examples?.id !== item.id && (
                    <blockquote
                      className="hr-card-inset px-3 py-2 text-[12px] italic"
                      style={{ color: "var(--hr-text-muted)" }}
                    >
                      “{item.sentence}”
                    </blockquote>
                  )}
                </article>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
