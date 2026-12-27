import { tr } from "../../lib/i18n";
import { useCallback, useEffect, useMemo, useState } from "react";
import {
  BookMarked,
  Check,
  Loader2,
  Plus,
  Search,
  Settings,
  X,
} from "lucide-react";
import {
  type DictionaryLookupResult,
  lookupDictionaryWord,
  upsertVocabWord,
} from "../../lib/tauri";

interface DictionaryPopoverProps {
  bookId: string;
  chapterTitle: string;
  initialWord: string;
  contextSentence?: string;
  rect: { left: number; top: number; bottom: number; width: number };
  onClose: () => void;
  onOpenSettings?: () => void;
  onStatus?: (msg: string) => void;
}

export function DictionaryPopover({
  bookId,
  chapterTitle,
  initialWord,
  contextSentence,
  rect,
  onClose,
  onOpenSettings,
  onStatus,
}: DictionaryPopoverProps) {
  const [query, setQuery] = useState(initialWord.trim());
  const [loading, setLoading] = useState(true);
  const [result, setResult] = useState<DictionaryLookupResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);

  const runLookup = useCallback(async (word: string) => {
    const clean = word.trim();
    if (!clean) return;
    setLoading(true);
    setError(null);
    setSaved(false);
    try {
      const res = await lookupDictionaryWord(clean);
      setResult(res);
    } catch (err) {
      setError(String(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void runLookup(initialWord);
  }, [initialWord, runLookup]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const pos = useMemo(() => {
    const estW = Math.min(400, Math.max(280, window.innerWidth - 16));
    const estH = Math.min(360, window.innerHeight - 100);
    const centerX = rect.left + rect.width / 2;
    const left = Math.max(
      8,
      Math.min(window.innerWidth - estW - 8, centerX - estW / 2),
    );
    const below = rect.bottom + 12;
    const top =
      below + estH <= window.innerHeight - 24
        ? below
        : Math.max(56, rect.top - estH - 12);
    return { left, top };
  }, [rect]);

  const handleSaveVocab = async () => {
    if (saving || !query.trim()) return;
    setSaving(true);
    try {
      const firstDef = result?.entries[0]?.plain_text?.slice(0, 600) ?? "";
      await upsertVocabWord({
        bookId,
        word: result?.entries[0]?.headword || query.trim(),
        sentence: contextSentence || null,
        definition: firstDef || null,
        chapterTitle: chapterTitle || null,
      });
      setSaved(true);
      onStatus?.(tr('"{0}" disimpan ke Kosakata.', query.trim()));
    } catch {
      onStatus?.(tr("Gagal menyimpan kata ke Kosakata."));
    } finally {
      setSaving(false);
    }
  };

  const scopedStyles = useMemo(() => {
    const all = new Set<string>();
    for (const entry of result?.entries ?? []) {
      for (const css of entry.scoped_css) {
        all.add(css);
      }
    }
    return Array.from(all).join("\n");
  }, [result]);

  return (
    <div
      onMouseDown={(e) => e.stopPropagation()}
      onClick={(e) => e.stopPropagation()}
      className="hr-popover fixed z-50 flex w-[400px] max-w-[calc(100vw-24px)] flex-col overflow-hidden"
      style={{
        left: `${pos.left}px`,
        top: `${pos.top}px`,
        maxHeight: "400px",
        color: "var(--hr-text)",
      }}
    >
      {scopedStyles && (
        <style data-yomiri-dict-css="true">{scopedStyles}</style>
      )}

      {/* Header + inline lookup input */}
      <div
        className="flex items-center gap-2 border-b px-3.5 py-2.5"
        style={{ borderColor: "var(--hr-border-subtle)" }}
      >
        <BookMarked
          className="h-4 w-4 shrink-0"
          style={{ color: "var(--hr-text-muted)" }}
        />
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void runLookup(query);
          }}
          className="flex flex-1 items-center gap-1.5"
        >
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={tr("Cari arti kata…")}
            className="w-full bg-transparent text-[13px] font-semibold outline-none"
            style={{ color: "var(--hr-text)" }}
          />
          <button
            type="submit"
            className="hr-icon-btn"
            style={{ width: 26, height: 26 }}
            title={tr("Cari")}
          >
            <Search className="h-3.5 w-3.5" />
          </button>
        </form>
        <button
          type="button"
          onClick={onClose}
          className="hr-icon-btn"
          style={{ width: 26, height: 26 }}
          title={tr("Tutup")}
        >
          <X className="h-3.5 w-3.5" />
        </button>
      </div>

      {/* Body */}
      <div
        className="flex-1 overflow-y-auto px-4 py-3"
        onClick={(e) => {
          const target = (e.target as HTMLElement | null)?.closest(
            "a[data-dict-entry]",
          ) as HTMLElement | null;
          if (target) {
            e.preventDefault();
            const nextWord = target.getAttribute("data-dict-entry");
            if (nextWord) {
              setQuery(nextWord);
              void runLookup(nextWord);
            }
          }
        }}
      >
        {loading ? (
          <div
            className="flex items-center gap-2 py-6 text-[12px]"
            style={{ color: "var(--hr-text-muted)" }}
          >
            <Loader2 className="h-4 w-4 animate-spin" />
            <span>{tr("Mencari di kamus lokal…")}</span>
          </div>
        ) : error ? (
          <div className="py-3 text-[12px]" style={{ color: "var(--hr-red)" }}>
            {error}
          </div>
        ) : result && result.entries.length > 0 ? (
          <div className="space-y-4">
            {result.entries.map((entry, i) => (
              <div
                key={`${entry.dictionary_id}-${i}`}
                className="space-y-1.5 border-b pb-3 last:border-b-0 last:pb-0"
                style={{ borderColor: "var(--hr-border-subtle)" }}
              >
                <div className="flex items-baseline justify-between gap-2">
                  <span className="text-[14px] font-semibold">
                    {entry.headword}
                  </span>
                  <span
                    className="text-[11px]"
                    style={{ color: "var(--hr-text-faint)" }}
                  >
                    {entry.dictionary_name}
                  </span>
                </div>
                <div
                  className="hr-dict-scope"
                  dangerouslySetInnerHTML={{ __html: entry.html }}
                />
              </div>
            ))}
          </div>
        ) : (
          <div className="space-y-3 py-2">
            <p
              className="text-[12px] leading-relaxed"
              style={{ color: "var(--hr-text-muted)" }}
            >
              {tr("Arti untuk")} <strong>{query}</strong>{" "}
              {tr("tidak ditemukan di kamus lokal Anda.")}
            </p>
            {result && result.suggestions.length > 0 && (
              <div className="space-y-1.5">
                <div
                  className="text-[11px]"
                  style={{ color: "var(--hr-text-faint)" }}
                >
                  {tr("Kata serupa:")}
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {result.suggestions.map((sug) => (
                    <button
                      key={sug}
                      type="button"
                      onClick={() => {
                        setQuery(sug);
                        void runLookup(sug);
                      }}
                      className="hr-pill-btn h-7 px-2.5 text-[11px]"
                    >
                      {sug}
                    </button>
                  ))}
                </div>
              </div>
            )}
            {onOpenSettings && (
              <button
                type="button"
                onClick={() => {
                  onClose();
                  onOpenSettings();
                }}
                className="hr-btn-ghost px-2"
              >
                <Settings className="h-3.5 w-3.5" />
                <span>{tr("Kelola atau tambah kamus lokal")}</span>
              </button>
            )}
          </div>
        )}
      </div>

      {/* Footer: Save to Vocabulary */}
      <div
        className="flex items-center justify-between border-t px-3.5 py-2"
        style={{
          backgroundColor: "var(--hr-surface)",
          borderColor: "var(--hr-border-subtle)",
        }}
      >
        <span
          className="truncate text-[11px]"
          style={{ color: "var(--hr-text-muted)" }}
        >
          {result && result.entries.length > 0
            ? tr("{0} entri ditemukan", result.entries.length)
            : tr("Simpan sebagai pengingat kata")}
        </span>
        <button
          type="button"
          disabled={saving || saved}
          onClick={() => void handleSaveVocab()}
          className="hr-btn-primary-sm disabled:opacity-60"
        >
          {saved ? (
            <>
              <Check className="h-3.5 w-3.5" />
              <span>{tr("Tersimpan")}</span>
            </>
          ) : (
            <>
              <Plus className="h-3.5 w-3.5" />
              <span>
                {saving ? tr("Menyimpan…") : tr("Simpan ke Kosakata")}
              </span>
            </>
          )}
        </button>
      </div>
    </div>
  );
}
