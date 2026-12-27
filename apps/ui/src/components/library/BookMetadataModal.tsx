import { tr } from "../../lib/i18n";
import { CoverPreview } from "./CoverPreview";
import { useState } from "react";
import { BookOpenCheck, Check, Globe, Search, Sparkles, X } from "lucide-react";
import {
  type Book,
  type BookDetailsPatch,
  type MetadataCandidate,
  applyBookMetadata,
  buildYomiriUrl,
  lookupBookMetadata,
  updateBookDetails,
} from "../../lib/tauri";
import { EmptyCover } from "./EmptyCover";

interface BookMetadataModalProps {
  book: Book;
  protocolOrigin: string;
  onClose: () => void;
  onSaved: (updated: Book) => void;
  onStatus: (msg: string) => void;
}

export function BookMetadataModal({
  book,
  protocolOrigin,
  onClose,
  onSaved,
  onStatus,
}: BookMetadataModalProps) {
  const [title, setTitle] = useState(book.title);
  const [author, setAuthor] = useState(book.author);
  const [publisher, setPublisher] = useState(book.publisher ?? "");
  const [publishedAt, setPublishedAt] = useState(book.published_at ?? "");
  const [isbn, setIsbn] = useState(book.isbn ?? "");
  const [language, setLanguage] = useState(book.language ?? "");
  const [subject, setSubject] = useState(book.subject ?? "");
  const [description, setDescription] = useState(book.description ?? "");
  const [coverUrl, setCoverUrl] = useState(book.cover_url ?? "");

  // Online lookup state
  const [queryIsbn, setQueryIsbn] = useState(book.isbn ?? "");
  const [queryTitle, setQueryTitle] = useState(book.title);
  const [queryAuthor, setQueryAuthor] = useState(
    book.author && book.author !== "Penulis Tidak Diketahui" ? book.author : "",
  );
  const [searching, setSearching] = useState(false);
  const [candidates, setCandidates] = useState<MetadataCandidate[]>([]);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const localCoverPreview = book.cover_hash
    ? buildYomiriUrl(protocolOrigin, `cover/${book.id}?v=${book.cover_hash}`)
    : null;
  // Use the local image for saved books. Only preview a new address once
  // the user finishes editing it or picks a metadata result.
  const [previewUrl, setPreviewUrl] = useState("");

  const handleLookup = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!queryIsbn.trim() && !queryTitle.trim() && !queryAuthor.trim()) {
      setSearchError(tr("Masukkan minimal ISBN, judul, atau nama penulis."));
      return;
    }
    setSearching(true);
    setSearchError(null);
    try {
      const list = await lookupBookMetadata({
        isbn: queryIsbn.trim() || null,
        title: queryTitle.trim() || null,
        author: queryAuthor.trim() || null,
        limit: 8,
      });
      setCandidates(list);
      if (list.length === 0) {
        setSearchError(tr("Tidak ditemukan hasil yang cocok."));
      }
    } catch (err) {
      setSearchError(String(err));
    } finally {
      setSearching(false);
    }
  };

  const applyCandidateToForm = (cand: MetadataCandidate) => {
    if (cand.title) setTitle(cand.title);
    if (cand.author) setAuthor(cand.author);
    if (cand.publisher) setPublisher(cand.publisher);
    if (cand.published_at) setPublishedAt(cand.published_at);
    if (cand.isbn) setIsbn(cand.isbn);
    if (cand.language) setLanguage(cand.language);
    if (cand.subject) setSubject(cand.subject);
    if (cand.description) setDescription(cand.description);
    if (cand.cover_url) {
      setCoverUrl(cand.cover_url);
      setPreviewUrl(cand.cover_url);
    }
  };

  const buildPatch = (overrideCand?: MetadataCandidate): BookDetailsPatch => ({
    book_id: book.id,
    title: (overrideCand?.title || title).trim() || book.title,
    author:
      (overrideCand?.author || author).trim() || "Penulis Tidak Diketahui",
    description:
      (overrideCand ? overrideCand.description : description)?.trim() || null,
    publisher:
      (overrideCand ? overrideCand.publisher : publisher)?.trim() || null,
    published_at:
      (overrideCand ? overrideCand.published_at : publishedAt)?.trim() || null,
    isbn: (overrideCand ? overrideCand.isbn : isbn)?.trim() || null,
    language: (overrideCand ? overrideCand.language : language)?.trim() || null,
    subject: (overrideCand ? overrideCand.subject : subject)?.trim() || null,
    cover_url:
      (overrideCand ? overrideCand.cover_url : coverUrl)?.trim() || null,
  });

  const handleSave = async (overrideCand?: MetadataCandidate) => {
    const patch = buildPatch(overrideCand);
    if (!patch.title) {
      onStatus(tr("Judul buku tidak boleh kosong."));
      return;
    }
    setSaving(true);
    try {
      const shouldDownloadCover =
        Boolean(patch.cover_url) && patch.cover_url !== book.cover_url;
      const updated = shouldDownloadCover
        ? await applyBookMetadata(patch)
        : await updateBookDetails(patch);
      onSaved(updated);
      onStatus(
        shouldDownloadCover
          ? tr("Metadata dan sampul baru berhasil diterapkan.")
          : tr("Detail buku berhasil diperbarui."),
      );
      onClose();
    } catch (err) {
      onStatus(tr("Gagal menyimpan detail buku: {0}", String(err)));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-4"
      style={{ backgroundColor: "rgba(0, 0, 0, 0.55)" }}
      onClick={onClose}
    >
      <div
        className="hr-popover flex max-h-[88vh] w-full max-w-4xl flex-col overflow-hidden"
        style={{ color: "var(--hr-text)" }}
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div
          className="flex shrink-0 items-center justify-between border-b px-5 py-4"
          style={{ borderColor: "var(--hr-border-subtle)" }}
        >
          <div className="flex items-center gap-2.5 text-[15px] font-semibold">
            <BookOpenCheck
              className="h-4 w-4"
              style={{ color: "var(--hr-text-muted)" }}
            />
            <span>{tr("Edit Metadata & Sampul Buku")}</span>
          </div>
          <button
            type="button"
            disabled={saving}
            onClick={onClose}
            className="hr-icon-btn"
            style={{ width: 30, height: 30 }}
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Body */}
        <div className="grid min-h-0 flex-1 grid-cols-1 overflow-y-auto lg:grid-cols-12">
          {/* Left: Manual Form */}
          <div
            className="space-y-4 border-b p-5 lg:col-span-6 lg:border-r lg:border-b-0"
            style={{ borderColor: "var(--hr-border-subtle)" }}
          >
            <div className="flex items-start gap-4">
              <div className="hr-cover aspect-[2/3.05] w-20 shrink-0">
                {previewUrl && previewUrl !== book.cover_url ? (
                  <CoverPreview url={previewUrl} title={title} />
                ) : localCoverPreview ? (
                  <img
                    src={localCoverPreview}
                    alt={title}
                    className="h-full w-full object-cover"
                  />
                ) : (
                  <EmptyCover
                    title={title || book.title}
                    author={author || book.author}
                    format={book.format}
                  />
                )}
              </div>
              <div className="min-w-0 flex-1 space-y-2.5">
                <label className="block space-y-1 text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    {tr("Judul *")}
                  </span>
                  <input
                    value={title}
                    onChange={(e) => setTitle(e.target.value)}
                    className="hr-input h-9 w-full px-3 text-xs font-medium"
                  />
                </label>
                <label className="block space-y-1 text-xs">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    {tr("Penulis")}
                  </span>
                  <input
                    value={author}
                    onChange={(e) => setAuthor(e.target.value)}
                    className="hr-input h-9 w-full px-3 text-xs"
                  />
                </label>
              </div>
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <label className="space-y-1 text-xs">
                <span style={{ color: "var(--hr-text-muted)" }}>
                  {tr("Penerbit")}
                </span>
                <input
                  value={publisher}
                  onChange={(e) => setPublisher(e.target.value)}
                  className="hr-input h-9 w-full px-3 text-xs"
                />
              </label>
              <label className="space-y-1 text-xs">
                <span style={{ color: "var(--hr-text-muted)" }}>
                  {tr("Tahun / Tanggal Terbit")}
                </span>
                <input
                  value={publishedAt}
                  onChange={(e) => setPublishedAt(e.target.value)}
                  placeholder={tr("mis. 2024")}
                  className="hr-input h-9 w-full px-3 text-xs tabular-nums"
                />
              </label>
              <label className="space-y-1 text-xs">
                <span style={{ color: "var(--hr-text-muted)" }}>ISBN</span>
                <input
                  value={isbn}
                  onChange={(e) => setIsbn(e.target.value)}
                  placeholder="978…"
                  className="hr-input h-9 w-full px-3 text-xs tabular-nums"
                />
              </label>
              <label className="space-y-1 text-xs">
                <span style={{ color: "var(--hr-text-muted)" }}>
                  {tr("Bahasa")}
                </span>
                <input
                  value={language}
                  onChange={(e) => setLanguage(e.target.value)}
                  placeholder="id / en"
                  className="hr-input h-9 w-full px-3 text-xs"
                />
              </label>
            </div>

            <label className="block space-y-1 text-xs">
              <span style={{ color: "var(--hr-text-muted)" }}>
                {tr("Kategori / Subjek")}
              </span>
              <input
                value={subject}
                onChange={(e) => setSubject(e.target.value)}
                placeholder={tr("Fiksi, Sejarah, Teknologi…")}
                className="hr-input h-9 w-full px-3 text-xs"
              />
            </label>

            <label className="block space-y-1 text-xs">
              <span style={{ color: "var(--hr-text-muted)" }}>
                {tr("Tautan Gambar Sampul (opsional)")}
              </span>
              <input
                value={coverUrl}
                onChange={(e) => setCoverUrl(e.target.value)}
                onBlur={() => setPreviewUrl(coverUrl.trim())}
                placeholder="https://…"
                className="hr-input h-9 w-full px-3 text-xs"
              />
            </label>

            <label className="block space-y-1 text-xs">
              <span style={{ color: "var(--hr-text-muted)" }}>
                {tr("Ringkasan / Deskripsi")}
              </span>
              <textarea
                rows={4}
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                className="hr-input w-full p-3 text-xs leading-relaxed"
              />
            </label>
          </div>

          {/* Right: Online Lookup */}
          <div className="flex flex-col space-y-4 p-5 lg:col-span-6">
            <div className="flex items-center gap-2 text-xs font-semibold">
              <Globe
                className="h-4 w-4"
                style={{ color: "var(--hr-text-muted)" }}
              />
              <span>{tr("Cari Metadata & Sampul Online")}</span>
            </div>

            <form
              onSubmit={(e) => void handleLookup(e)}
              className="hr-card-inset space-y-2.5 rounded-xl p-3.5"
            >
              <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                <input
                  value={queryIsbn}
                  onChange={(e) => setQueryIsbn(e.target.value)}
                  placeholder={tr("ISBN (paling akurat)")}
                  className="hr-input h-8 px-2.5 text-xs tabular-nums"
                />
                <input
                  value={queryAuthor}
                  onChange={(e) => setQueryAuthor(e.target.value)}
                  placeholder={tr("Nama penulis")}
                  className="hr-input h-8 px-2.5 text-xs"
                />
              </div>
              <div className="flex gap-2">
                <input
                  value={queryTitle}
                  onChange={(e) => setQueryTitle(e.target.value)}
                  placeholder={tr("Judul buku…")}
                  className="hr-input h-8 min-w-0 flex-1 px-2.5 text-xs"
                />
                <button
                  type="submit"
                  disabled={searching}
                  className="hr-btn-primary-sm h-8 shrink-0 disabled:opacity-50"
                >
                  <Search className="h-3.5 w-3.5" />
                  <span>{searching ? tr("Mencari…") : tr("Cari")}</span>
                </button>
              </div>
            </form>

            {searchError && (
              <div
                className="hr-card-inset rounded-xl px-3.5 py-2.5 text-xs"
                style={{ color: "var(--hr-amber)" }}
              >
                {searchError}
              </div>
            )}

            <div className="flex-1 space-y-2.5 overflow-y-auto pr-1">
              {candidates.length === 0 && !searching && !searchError ? (
                <div
                  className="flex h-44 flex-col items-center justify-center text-center text-xs"
                  style={{ color: "var(--hr-text-faint)" }}
                >
                  <Sparkles className="mb-2 h-5 w-5 opacity-70" />
                  <p className="max-w-xs leading-relaxed">
                    {tr(
                      "Telusuri katalog Open Library & Google Books untuk mengisi detail dan sampul resolusi tinggi secara otomatis.",
                    )}
                  </p>
                </div>
              ) : (
                candidates.map((cand, idx) => (
                  <div
                    key={`${cand.source}-${cand.isbn ?? cand.title}-${idx}`}
                    className="hr-card-inset flex gap-3 rounded-xl p-3"
                  >
                    <div className="hr-cover aspect-[2/3.05] w-14 shrink-0">
                      {cand.cover_url ? (
                        <CoverPreview
                          key={cand.cover_url}
                          url={cand.cover_url}
                          title={cand.title}
                        />
                      ) : (
                        <EmptyCover
                          title={cand.title}
                          author={cand.author}
                          format={book.format}
                        />
                      )}
                    </div>
                    <div className="flex min-w-0 flex-1 flex-col">
                      <div className="flex items-start justify-between gap-2">
                        <div className="line-clamp-1 text-xs font-semibold">
                          {cand.title}
                        </div>
                        <span
                          className="shrink-0 rounded-full px-2 py-0.5 text-[10px]"
                          style={{
                            backgroundColor: "var(--hr-surface)",
                            color: "var(--hr-text-muted)",
                          }}
                        >
                          {cand.source}
                        </span>
                      </div>
                      <div
                        className="truncate text-[11px]"
                        style={{ color: "var(--hr-text-muted)" }}
                      >
                        {cand.author}
                        {cand.published_at ? ` · ${cand.published_at}` : ""}
                        {cand.publisher ? ` · ${cand.publisher}` : ""}
                      </div>
                      {cand.description && (
                        <p
                          className="mt-1 line-clamp-2 text-[11px] leading-snug"
                          style={{ color: "var(--hr-text-faint)" }}
                        >
                          {cand.description}
                        </p>
                      )}
                      <div className="mt-2 flex flex-wrap gap-1.5">
                        <button
                          type="button"
                          onClick={() => applyCandidateToForm(cand)}
                          className="hr-pill-btn !h-7 !px-2.5 text-[11px]"
                          style={{
                            backgroundColor: "var(--hr-surface)",
                            color: "var(--hr-text)",
                          }}
                        >
                          {tr("Isi Formulir")}
                        </button>
                        <button
                          type="button"
                          disabled={saving}
                          onClick={() => void handleSave(cand)}
                          className="hr-btn-primary-sm !h-7 !px-2.5 text-[11px] disabled:opacity-50"
                        >
                          <Check className="h-3 w-3" />
                          <span>{tr("Terapkan")}</span>
                        </button>
                      </div>
                    </div>
                  </div>
                ))
              )}
            </div>
          </div>
        </div>

        {/* Footer */}
        <div
          className="flex shrink-0 items-center justify-end gap-2 border-t px-5 py-3.5"
          style={{ borderColor: "var(--hr-border-subtle)" }}
        >
          <button
            type="button"
            disabled={saving}
            onClick={onClose}
            className="hr-btn-ghost"
          >
            {tr("Batal")}
          </button>
          <button
            type="button"
            disabled={saving}
            onClick={() => void handleSave()}
            className="hr-btn-primary-sm disabled:opacity-50"
          >
            {saving ? tr("Menyimpan…") : tr("Simpan Perubahan")}
          </button>
        </div>
      </div>
    </div>
  );
}
