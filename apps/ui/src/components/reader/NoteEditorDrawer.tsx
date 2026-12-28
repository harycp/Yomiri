import { clearDraft, flushDraft, recoverDraft, scheduleDraft } from "../../lib/noteDrafts";
import { tr, type Message } from "../../lib/i18n";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  Copy,
  Eye,
  Highlighter,
  Image as ImageIcon,
  Maximize2,
  Minimize2,
  Plus,
  Save,
  Strikethrough,
  Tag,
  Trash2,
  Underline,
  Waves,
  X,
} from "lucide-react";
import { HIGHLIGHT_PALETTES } from "../../lib/highlightEngine";
import {
  type HighlightStyle,
  type Note,
  type NoteDraft,
  type NoteContentFormat,
  renderNotePreview,
} from "../../lib/tauri";

const DRAWER_WIDTH_STORAGE_KEY = "yomiri_note_drawer_width";

interface NoteEditorDrawerProps {
  note: Note;
  availableTags: string[];
  onSave: (updated: Note) => Promise<void> | void;
  onDelete?: (noteId: string) => Promise<void> | void;
  onAddGlobalTag?: (tag: string) => void;
  onOpenQuoteCard?: (note: Note) => void;
  onClose: () => void;
  mobileSheet?: boolean;
}

const STYLE_BUTTONS: {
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
  { id: "wavy", label: "Gelombang", icon: <Waves className="h-3.5 w-3.5" /> },
  {
    id: "strikethrough",
    label: "Coret",
    icon: <Strikethrough className="h-3.5 w-3.5" />,
  },
];

export function NoteEditorDrawer({
  note,
  availableTags,
  onSave,
  onDelete,
  onAddGlobalTag,
  onOpenQuoteCard,
  onClose,
  mobileSheet = false,
}: NoteEditorDrawerProps) {
  const [content, setContent] = useState(note.note_content);
  const [format, setFormat] = useState<NoteContentFormat>(
    note.content_format === "ink_svg" ? "text" : note.content_format,
  );
  const [style, setStyle] = useState<HighlightStyle>(note.highlight_style);
  const [colorHex, setColorHex] = useState(note.color_hex || "#FEF3CD");
  const [tags, setTags] = useState<string[]>(note.tags ?? []);
  const [newTag, setNewTag] = useState("");
  const [previewMode, setPreviewMode] = useState(false);
  const [previewHtml, setPreviewHtml] = useState("");
  const [saving, setSaving] = useState(false);
  const [floating, setFloating] = useState(false);
  const [widthPx, setWidthPx] = useState<number>(() => {
    try {
      const saved = Number(localStorage.getItem(DRAWER_WIDTH_STORAGE_KEY));
      if (Number.isFinite(saved) && saved >= 280 && saved <= 640) return saved;
    } catch {
      // ignore
    }
    return 352;
  });
  const resizingRef = useRef(false);

  const [ready, setReady] = useState(false);
  const [recovery, setRecovery] = useState<NoteDraft | null>(null);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const [feedback, setFeedback] = useState("");
  const revision = useRef(0);
  const original = JSON.stringify({
    note_content: note.note_content, content_format: note.content_format === "ink_svg" ? "text" : note.content_format,
    highlight_style: note.highlight_style, color_hex: note.color_hex || "#FEF3CD", tags: note.tags ?? [],
  });

  useLayoutEffect(() => {
    let active = true;
    void recoverDraft(note.id).then((draft) => {
      if (!active) return;
      if (draft && JSON.stringify(draft) !== original) setRecovery(draft);
      setReady(true);
    }).catch(() => {
      if (active) setFeedback(tr("Draf gagal dibaca. Tutup lalu coba lagi."));
    });
    return () => { active = false; void flushDraft(note.id); };
  }, [note.id, original]);

  useLayoutEffect(() => {
    if (!ready || recovery) return;
    const draft: NoteDraft = { note_content: content, content_format: format, highlight_style: style, color_hex: colorHex, tags };
    const dirty = JSON.stringify(draft) !== original;
    if (!dirty && !revision.current) return;
    const current = ++revision.current;
    setFeedback(tr("Menyimpan…"));
    scheduleDraft(note.id, dirty ? draft : null, (ok) => {
      if (current === revision.current) {
        setFeedback(ok ? (dirty ? tr("Draf tersimpan") : "") : tr("Draf gagal disimpan."));
      }
    });
  }, [note.id, ready, recovery, content, format, style, colorHex, tags, original]);

  const blocked = !ready || Boolean(recovery) || saving;

  useEffect(() => {
    const onMove = (e: PointerEvent) => {
      if (!resizingRef.current) return;
      const next = Math.max(280, Math.min(640, window.innerWidth - e.clientX));
      setWidthPx(next);
    };
    const onUp = () => {
      if (!resizingRef.current) return;
      resizingRef.current = false;
      try {
        localStorage.setItem(DRAWER_WIDTH_STORAGE_KEY, String(widthPx));
      } catch {
        // ignore
      }
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, [widthPx]);

  useEffect(() => {
    if (!previewMode) return;
    let cancelled = false;
    void renderNotePreview(content, format).then((html) => {
      if (!cancelled) setPreviewHtml(html);
    });
    return () => {
      cancelled = true;
    };
  }, [content, format, previewMode]);

  const allTagOptions = Array.from(new Set([...availableTags, ...tags])).sort();

  const toggleTag = (tag: string) => {
    setTags((prev) =>
      prev.includes(tag) ? prev.filter((t) => t !== tag) : [...prev, tag],
    );
  };

  const handleAddNewTag = () => {
    const clean = newTag.trim();
    if (!clean) return;
    if (!tags.includes(clean)) {
      setTags((prev) => [...prev, clean]);
    }
    onAddGlobalTag?.(clean);
    setNewTag("");
  };

  const handleSave = async () => {
    if (blocked) return;
    setSaving(true);
    try {
      await onSave({
        ...note,
        note_content: content,
        content_format: format,
        highlight_style: style,
        color_hex: colorHex,
        tags,
        updated_at: new Date().toISOString(),
      });
      await clearDraft(note.id);
      onClose();
    } catch {
      setFeedback(tr("Perubahan gagal disimpan."));
    } finally {
      setSaving(false);
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (
      (e.ctrlKey || e.metaKey) &&
      e.key === "Enter" &&
      !e.repeat &&
      !e.nativeEvent.isComposing
    ) {
      e.preventDefault();
      void handleSave();
    }
  };

  return (
    <aside
      className={
        mobileSheet
          ? "hr-sheet-up hr-safe-bottom relative flex max-h-[86vh] w-full flex-col overflow-hidden rounded-t-2xl border-t text-xs"
          : floating
            ? "hr-popover fixed right-6 top-16 bottom-12 z-40 flex flex-col overflow-hidden text-xs"
            : "relative flex shrink-0 flex-col border-l text-xs"
      }
      style={{
        width: mobileSheet ? "100%" : `${widthPx}px`,
        backgroundColor: mobileSheet
          ? "var(--hr-elevated)"
          : "var(--hr-surface)",
        borderColor:
          mobileSheet || floating
            ? "var(--hr-border)"
            : "var(--hr-border-subtle)",
        boxShadow: mobileSheet ? "var(--hr-shadow)" : undefined,
      }}
    >
      {/* Left-edge drag resize handle (desktop only) */}
      {!mobileSheet && (
        <div
          role="separator"
          aria-orientation="vertical"
          title={tr("Seret untuk mengubah lebar editor catatan")}
          onPointerDown={(e) => {
            e.preventDefault();
            resizingRef.current = true;
          }}
          className="absolute bottom-0 left-0 top-0 z-10 w-1.5 cursor-ew-resize hover:bg-[var(--hr-hover)]"
        />
      )}

      {/* Header */}
      <div
        className="flex h-12 shrink-0 items-center justify-between border-b px-4"
        style={{ borderColor: "var(--hr-border-subtle)" }}
      >
        <span className="text-[13px] font-semibold">
          {tr("Catatan & Sorotan")}
        </span>
        <div className="flex items-center gap-0.5">
          {onOpenQuoteCard && (
            <button
              type="button"
              onClick={() =>
                onOpenQuoteCard({
                  ...note,
                  note_content: content,
                  highlight_style: style,
                  color_hex: colorHex,
                  tags,
                })
              }
              title={tr("Buat kartu kutipan")}
              className="hr-icon-btn"
              style={{ width: 30, height: 30 }}
            >
              <ImageIcon className="h-3.5 w-3.5" />
            </button>
          )}
          <button
            type="button"
            onClick={() => setFloating((v) => !v)}
            title={
              floating ? tr("Tempelkan ke sisi kanan") : tr("Mode mengambang")
            }
            className="hr-icon-btn"
            style={{ width: 30, height: 30 }}
          >
            {floating ? (
              <Minimize2 className="h-3.5 w-3.5" />
            ) : (
              <Maximize2 className="h-3.5 w-3.5" />
            )}
          </button>
          <button
            type="button"
            onClick={onClose}
            className="hr-icon-btn"
            style={{ width: 30, height: 30 }}
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {feedback && <p className="px-4 pt-2 text-xs" role="status">{feedback}</p>}
      {recovery && (
        <div className="hr-card-inset m-3 space-y-2 p-3 text-xs">
          <p>{confirmDiscard ? tr("Hapus draf ini secara permanen?") : tr("Ada draf yang belum diterapkan.")}</p>
          <p className="line-clamp-3 text-[var(--hr-text-muted)]">{recovery.note_content}</p>
          <div className="flex gap-2">
            <button type="button" className="hr-btn-primary-sm" onClick={() => {
              setContent(recovery.note_content); setFormat(recovery.content_format);
              setStyle(recovery.highlight_style); setColorHex(recovery.color_hex);
              setTags(recovery.tags); setRecovery(null);
            }}>{tr("Pulihkan")}</button>
            <button type="button" className="hr-pill-btn" onClick={async () => {
              if (!confirmDiscard) { setConfirmDiscard(true); return; }
              try { await clearDraft(note.id); setRecovery(null); }
              catch { setFeedback(tr("Perubahan gagal disimpan.")); }
            }}>{confirmDiscard ? tr("Ya, hapus") : tr("Buang draf")}</button>
          </div>
        </div>
      )}
      {/* Body */}
      <div inert={blocked} className="flex flex-1 flex-col gap-4 overflow-y-auto p-4">
        {/* Quoted Passage Preview */}
        <div
          className="rounded-xl border-l-3 p-3 text-xs leading-relaxed"
          style={{
            backgroundColor: "var(--hr-bg)",
            borderLeftColor: colorHex,
            color: "var(--hr-text)",
          }}
        >
          <div className="line-clamp-4 italic">“{note.quote_text}”</div>
          <div
            className="mt-2 flex items-center justify-between text-[11px]"
            style={{ color: "var(--hr-text-faint)" }}
          >
            <span className="truncate">
              {note.chapter_title} · {note.percentage.toFixed(1)}%
            </span>
            <button
              type="button"
              onClick={() =>
                void navigator.clipboard.writeText(note.quote_text)
              }
              title={tr("Salin kutipan")}
              className="hr-icon-btn ml-2 shrink-0"
              style={{ width: 24, height: 24 }}
            >
              <Copy className="h-3 w-3" />
            </button>
          </div>
        </div>

        {/* Highlight Style & Color Picker */}
        <div>
          <div
            className="mb-2 text-[11px] font-medium"
            style={{ color: "var(--hr-text-muted)" }}
          >
            {tr("Gaya & warna sorotan")}
          </div>
          <div className="flex items-center justify-between gap-2">
            <div className="hr-segment">
              {STYLE_BUTTONS.map((btn) => {
                const active = style === btn.id;
                return (
                  <button
                    key={btn.id}
                    type="button"
                    title={tr(btn.label)}
                    onClick={() => setStyle(btn.id)}
                    className="hr-segment-btn"
                    data-active={active}
                    style={{ padding: "0 8px", height: 26 }}
                  >
                    {btn.icon}
                  </button>
                );
              })}
            </div>
            <div className="flex items-center gap-1.5">
              {HIGHLIGHT_PALETTES[style].map((hex) => {
                const active = colorHex.toLowerCase() === hex.toLowerCase();
                return (
                  <button
                    key={hex}
                    type="button"
                    onClick={() => setColorHex(hex)}
                    className="h-4.5 w-4.5 rounded-full transition-transform hover:scale-110"
                    style={{
                      backgroundColor: hex,
                      boxShadow: active
                        ? "0 0 0 2px var(--hr-surface), 0 0 0 3.5px var(--hr-text)"
                        : "inset 0 0 0 1px rgba(128,128,128,0.35)",
                    }}
                  />
                );
              })}
              <input
                type="color"
                value={colorHex}
                onChange={(e) => setColorHex(e.target.value)}
                title={tr("Warna kustom")}
                className="h-5 w-5 cursor-pointer rounded-full border-0 bg-transparent p-0"
              />
            </div>
          </div>
        </div>

        {/* Format Mode + Preview Switch */}
        <div className="flex items-center justify-between">
          <div className="hr-segment">
            {(
              [
                { id: "text", label: tr("Biasa") },
                { id: "markdown", label: tr("Format rapi") },
                { id: "html", label: tr("Lanjutan") },
              ] as { id: NoteContentFormat; label: string }[]
            ).map((opt) => (
              <button
                key={opt.id}
                type="button"
                onClick={() => setFormat(opt.id)}
                className="hr-segment-btn"
                data-active={format === opt.id}
                style={{ height: 26, fontSize: 11.5 }}
              >
                {opt.label}
              </button>
            ))}
          </div>

          {format !== "text" && (
            <button
              type="button"
              onClick={() => setPreviewMode((v) => !v)}
              className="hr-btn-ghost"
              data-active={previewMode}
            >
              <Eye className="h-3.5 w-3.5" />
              <span>{previewMode ? "Edit" : tr("Pratinjau")}</span>
            </button>
          )}
        </div>

        {/* Note Editor or Sanitized Preview */}
        {previewMode && format !== "text" ? (
          <div
            className="hr-reader-prose hr-card-inset min-h-36 p-3 text-[13px] leading-relaxed"
            dangerouslySetInnerHTML={{
              __html:
                previewHtml ||
                tr("<p style='opacity:0.5'>Tidak ada isi catatan.</p>"),
            }}
          />
        ) : (
          <textarea
            value={content}
            onChange={(e) => setContent(e.target.value)}
            onKeyDown={handleKeyDown}
            rows={7}
            placeholder={
              format === "markdown"
                ? tr(
                    "Tulis catatan dengan format rapi (tebal, miring, daftar)…",
                  )
                : format === "html"
                  ? tr("Tulis catatan dengan format lanjutan…")
                  : tr("Tulis catatan Anda… (Ctrl+Enter simpan)")
            }
            className="hr-input w-full resize-y p-3 text-[13px] leading-relaxed"
          />
        )}

        {/* Tags */}
        <div>
          <div
            className="mb-2 flex items-center gap-1.5 text-[11px] font-medium"
            style={{ color: "var(--hr-text-muted)" }}
          >
            <Tag className="h-3.5 w-3.5" />
            <span>Tag</span>
          </div>
          {allTagOptions.length > 0 && (
            <div className="mb-2 flex flex-wrap gap-1.5">
              {allTagOptions.map((tag) => {
                const active = tags.includes(tag);
                return (
                  <button
                    key={tag}
                    type="button"
                    onClick={() => toggleTag(tag)}
                    className="rounded-full px-2.5 py-1 text-[11px] transition-colors"
                    style={{
                      backgroundColor: active
                        ? "var(--hr-selected)"
                        : "var(--hr-bg)",
                      color: active ? "var(--hr-text)" : "var(--hr-text-muted)",
                      fontWeight: active ? 600 : 400,
                    }}
                  >
                    #{tag}
                  </button>
                );
              })}
            </div>
          )}

          <div className="flex gap-1.5">
            <input
              value={newTag}
              onChange={(e) => setNewTag(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  handleAddNewTag();
                }
              }}
              placeholder={tr("Tambah tag baru…")}
              className="hr-input h-8 flex-1 px-3 text-xs"
            />
            <button
              type="button"
              onClick={handleAddNewTag}
              className="hr-icon-btn"
              style={{
                width: 32,
                height: 32,
                backgroundColor: "var(--hr-bg)",
              }}
            >
              <Plus className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      </div>

      {/* Footer Actions */}
      <div
        className="flex items-center justify-between border-t px-4 py-3"
        style={{ borderColor: "var(--hr-border-subtle)" }}
      >
        {onDelete && note.id ? (
          <button
            type="button"
            disabled={blocked}
            onClick={async () => {
              setSaving(true);
              try {
                await flushDraft(note.id);
                await onDelete(note.id);
                onClose();
              } catch { setFeedback(tr("Perubahan gagal disimpan.")); }
              finally { setSaving(false); }
            }}
            className="hr-btn-ghost"
            data-danger="true"
          >
            <Trash2 className="h-3.5 w-3.5" />
            <span>{tr("Hapus")}</span>
          </button>
        ) : (
          <span />
        )}

        <button
          type="button"
          disabled={blocked}
          onClick={() => void handleSave()}
          className="hr-btn-primary-sm disabled:opacity-50"
        >
          <Save className="h-3.5 w-3.5" />
          <span>{saving ? tr("Menyimpan…") : tr("Simpan")}</span>
        </button>
      </div>
    </aside>
  );
}
