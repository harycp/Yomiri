import {
  baseForms,
  languageOf,
  type phrasebook,
  createGlossary,
} from "../../lib/readerLanguage";
import {
  OfflineSpeechController,
  discoverLocalVoices,
} from "../../lib/speechController";
import { isAndroidUserAgent } from "../../lib/useIsMobile";
import { useRef } from "react";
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
  readerState,
  translationPack,
  saveVocabExample,
  readerAudio,
  isTauriRuntime,
  type TextAnchor,
} from "../../lib/tauri";

const historyQueue = new Map<string, Promise<unknown>>();
function historyChange(
  bookId: string,
  change: Parameters<typeof readerState>[1],
) {
  const pending = (historyQueue.get(bookId) ?? Promise.resolve()).then(() =>
    readerState(bookId, change),
  );
  const tail = pending.then(
    () => {},
    () => {},
  );
  historyQueue.set(bookId, tail);
  void tail.then(() => {
    if (historyQueue.get(bookId) === tail) historyQueue.delete(bookId);
  });
  return pending;
}

function shorten(text: string, n: number) {
  return text.slice(0, n).replace(/[\ud800-\udbff]$/u, "");
}
function term(text: string) {
  return text.trim().replace(/\s+/gu, " ").normalize("NFC");
}

interface DictionaryPopoverProps {
  bookId: string;
  chapterTitle: string;
  initialWord: string;
  chapter: number;
  anchor?: TextAnchor;
  paragraph?: string;
  language?: string | null;
  pause: () => void;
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
  chapter,
  anchor,
  paragraph,
  language,
  pause,
  contextSentence,
  rect,
  onClose,
  onOpenSettings,
  onStatus,
}: DictionaryPopoverProps) {
  const [query, setQuery] = useState(term(initialWord));
  const [loading, setLoading] = useState(true);
  const [result, setResult] = useState<DictionaryLookupResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);

  const [history, setHistory] = useState<string[]>([]);
  const [chosen, setChosen] = useState(0);
  const [pack, setPack] = useState<[string, string][]>([]);
  const [submitted, setSubmitted] = useState(term(initialWord));
  const [manualDirection, setDirection] = useState<boolean | null>(null);
  const [packStatus, setPackStatus] = useState<"loading" | "ready" | "failed">(
    "loading",
  );
  const controller = useRef<OfflineSpeechController | null>(null);
  const voiceToken = useRef("");
  const request = useRef(0);
  const historyRequest = useRef(0);
  const speech = useRef(0);
  const glossary = useMemo(() => createGlossary(pack), [pack]);
  const detected = useMemo(
    () =>
      glossary.language(
        submitted,
        languageOf(paragraph ?? "", language || "en"),
      ),
    [glossary, submitted, paragraph, language],
  );
  const reverse =
    manualDirection ?? (detected === "id" || detected.startsWith("id-"));
  const stopVoice = useCallback(() => {
    speech.current++;
    controller.current?.stop();
    if (voiceToken.current)
      void readerAudio({ action: "stop", token: voiceToken.current }).catch(
        () => {},
      );
    voiceToken.current = "";
  }, []);
  const statusRef = useRef(onStatus);
  statusRef.current = onStatus;
  const changeHistory = useCallback(
    (change: Parameters<typeof readerState>[1]) => {
      const ticket = ++historyRequest.current;
      void historyChange(bookId, change)
        .then((s) => {
          if (ticket === historyRequest.current) setHistory(s.history);
        })
        .catch(() => {
          if (ticket === historyRequest.current)
            statusRef.current?.(tr("Riwayat kamus tidak tersedia."));
        });
    },
    [bookId],
  );
  const translate = glossary.translator(reverse);
  const meaning = useMemo(
    () => translate(shorten(submitted, 3500)),
    [translate, submitted],
  );
  const original = paragraph ? shorten(paragraph.trim(), 3500) : "";
  const unchanged = term(query) === submitted;
  const [showParallel, setParallel] = useState(false);

  const runLookup = useCallback(
    async (word: string) => {
      const clean = term(word);
      if (!clean) return;
      const seq = ++request.current;
      stopVoice();
      setQuery(clean);
      setSubmitted(clean);
      setChosen(0);
      setResult(null);
      setSaved(false);
      setLoading(true);
      setError(null);
      setDirection(null);
      changeHistory(
        clean.length <= 100 ? { kind: "lookup", word: clean } : null,
      );
      if (clean.length > 1024) {
        setLoading(false);
        return;
      }
      try {
        let res = await lookupDictionaryWord(clean);
        if (!res.entries.length) {
          for (const form of baseForms(clean)) {
            if (seq !== request.current) return;
            const candidate = await lookupDictionaryWord(form);
            if (candidate.entries.length) {
              res = candidate;
              break;
            }
          }
        }
        if (seq === request.current) setResult(res);
      } catch {
        if (seq === request.current) setError(tr("Kamus belum dapat dibuka."));
      } finally {
        if (seq === request.current) setLoading(false);
      }
    },
    [changeHistory, stopVoice],
  );

  useEffect(() => {
    void runLookup(initialWord);
    let live = true;
    setPackStatus("loading");
    void translationPack()
      .then((entries) => {
        if (live) {
          setPack(entries);
          setPackStatus("ready");
        }
      })
      .catch(() => {
        if (live) {
          setPack([]);
          setPackStatus("failed");
        }
      });
    return () => {
      live = false;
      request.current++;
      historyRequest.current++;
      stopVoice();
    };
  }, [initialWord, runLookup, stopVoice]);
  async function pronounce() {
    pause();
    stopVoice();
    const text = shorten(submitted, 240);
    const seq = speech.current;
    const fail = () => {
      if (seq === speech.current)
        onStatus?.(tr("Suara luring tidak tersedia."));
    };
    const langHint =
      manualDirection === null ? detected : reverse ? "id" : "en";
    if (isAndroidUserAgent() && isTauriRuntime()) {
      voiceToken.current = crypto.randomUUID();
      await readerAudio({
        action: "start",
        token: voiceToken.current,
        clips: [{ text, lang: langHint, pause: 0 }],
      }).catch(fail);
    } else {
      controller.current ??= new OfflineSpeechController();
      const voices = await discoverLocalVoices().catch(() => []);
      if (!voices.length) {
        fail();
        return;
      }
      if (seq === speech.current)
        controller.current.speakText({
          text,
          rate: 1,
          langHint,
          voiceUri: null,
          availableVoices: voices,
          onFinished: () => {},
          onError: fail,
        });
    }
  }
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const [viewport, setViewport] = useState(() => ({
    width: window.innerWidth,
    height: window.innerHeight,
    x: 0,
    y: 0,
  }));
  useEffect(() => {
    const view = window.visualViewport;
    const resize = () =>
      setViewport({
        width: view?.width ?? window.innerWidth,
        height: view?.height ?? window.innerHeight,
        x: view?.offsetLeft ?? 0,
        y: view?.offsetTop ?? 0,
      });
    resize();
    window.addEventListener("resize", resize);
    view?.addEventListener("resize", resize);
    view?.addEventListener("scroll", resize);
    return () => {
      window.removeEventListener("resize", resize);
      view?.removeEventListener("resize", resize);
      view?.removeEventListener("scroll", resize);
    };
  }, []);
  const width = Math.min(400, Math.max(0, viewport.width - 24));
  const height = Math.min(520, Math.max(0, viewport.height - 24));
  const left =
    viewport.x +
    Math.max(
      12,
      Math.min(
        viewport.width - width - 12,
        rect.left + rect.width / 2 - width / 2 - viewport.x,
      ),
    );
  const top =
    viewport.y +
    Math.max(
      12,
      Math.min(
        viewport.height - height - 12,
        rect.bottom + 12 - viewport.y + height <= viewport.height - 12
          ? rect.bottom + 12 - viewport.y
          : rect.top - 12 - height - viewport.y,
      ),
    );
  const canSave =
    !saving &&
    !saved &&
    !loading &&
    !!submitted &&
    submitted.length <= 240 &&
    unchanged &&
    packStatus !== "loading";
  const handleSaveVocab = async () => {
    if (!canSave) return;
    const ticket = request.current;
    setSaving(true);
    try {
      const entry = result?.entries[chosen];
      const definition =
        shorten(entry?.plain_text?.trim() ?? "", 600) ||
        (meaning.matched ? shorten(meaning.text, 600) : null);
      const word = entry?.headword?.trim() || submitted;
      if (submitted === term(initialWord)) {
        await saveVocabExample(bookId, word, definition, chapterTitle, {
          chapter,
          anchor: anchor ?? null,
          sentence: contextSentence || submitted,
        });
      } else await upsertVocabWord({ bookId, word, definition });
      if (ticket === request.current) setSaved(true);
      onStatus?.(tr('"{0}" disimpan ke Kosakata.', word));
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
      role="dialog"
      aria-label={tr("Arti")}
      onMouseDown={(e) => e.stopPropagation()}
      onClick={(e) => e.stopPropagation()}
      className="hr-popover fixed z-50 flex w-[400px] max-w-[calc(100vw-24px)] flex-col overflow-hidden"
      style={{
        left: `max(${left}px,env(safe-area-inset-left,0px))`,
        top: `max(${top}px,env(safe-area-inset-top,0px))`,
        width,
        maxWidth:
          "calc(100vw - env(safe-area-inset-right,0px) - env(safe-area-inset-left,0px) - 24px)",
        maxHeight: `calc(${height}px - env(safe-area-inset-top,0px) - env(safe-area-inset-bottom,0px))`,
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
          className="flex min-w-0 flex-1 items-center gap-1.5"
        >
          <input
            type="text"
            value={query}
            maxLength={3500}
            autoComplete="off"
            spellCheck={false}
            aria-label={tr("Cari arti kata…")}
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
        className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 py-3 [overflow-wrap:anywhere]"
        onClick={(e) => {
          const target = (e.target as HTMLElement | null)?.closest(
            "a[data-dict-entry]",
          ) as HTMLElement | null;
          if (target) {
            e.preventDefault();
            const nextWord = target.getAttribute("data-dict-entry");
            if (nextWord?.trim() && nextWord.length <= 1024) {
              setQuery(nextWord);
              void runLookup(nextWord);
            }
          }
        }}
      >
        <div className="mb-3 space-y-2 text-xs">
          <div className="flex flex-wrap items-center justify-between gap-1">
            <span>
              {tr("Bahasa perkiraan")} · {detected.toUpperCase()}
            </span>
            <button
              className="hr-pill-btn"
              disabled={!unchanged || !submitted || packStatus === "loading"}
              onClick={() => void pronounce()}
            >
              {tr("Dengarkan istilah")}
            </button>
          </div>
          <div className="hr-card-inset space-y-2 break-words p-3">
            <div className="font-medium">{tr("Terjemahan frasa")}</div>
            <button
              className="hr-pill-btn"
              title={tr("Ganti arah bahasa")}
              disabled={saving || packStatus === "loading"}
              onClick={() => {
                stopVoice();
                setDirection(!reverse);
                setSaved(false);
              }}
            >
              {reverse
                ? tr("Indonesia ke Inggris")
                : tr("Inggris ke Indonesia")}{" "}
              ⇄
            </button>
            {packStatus === "failed" && (
              <p role="status">
                {tr("Paket frasa tidak tersedia. Menggunakan daftar bawaan.")}
              </p>
            )}
            <p className="text-sm" dir="auto" aria-live="polite">
              {packStatus === "loading"
                ? tr("Mencari di kamus lokal…")
                : meaning.matched
                  ? meaning.text
                  : tr("Belum ada padanan.")}
            </p>
            {packStatus !== "loading" && meaning.matched > 0 && (
              <p style={{ color: "var(--hr-text-muted)" }}>
                {meaning.missing
                  ? tr(
                      "Terjemahan parsial · {0} kata tetap dalam bahasa asal.",
                      meaning.missing,
                    )
                  : tr("Berdasarkan frasa lokal. Periksa konteks kalimat.")}
              </p>
            )}
            {original && packStatus !== "loading" && (
              <>
                <button
                  className="hr-btn-ghost"
                  aria-expanded={showParallel}
                  onClick={() => setParallel(!showParallel)}
                >
                  {tr("Baca dua bahasa")}
                </button>
                {showParallel && (
                  <ParallelText original={original} translate={translate} />
                )}
              </>
            )}
          </div>
          {history.length > 0 && (
            <details>
              <summary className="cursor-pointer">
                {tr("Riwayat buku ini")}
              </summary>
              <div className="mt-2 flex flex-wrap gap-1">
                {history.map((w) => (
                  <button
                    className="hr-pill-btn max-w-full"
                    key={w}
                    onClick={() => {
                      setQuery(w);
                      void runLookup(w);
                    }}
                  >
                    <span className="truncate">{w}</span>
                  </button>
                ))}
                <button
                  className="hr-btn-ghost"
                  onClick={() => changeHistory({ kind: "clear_history" })}
                >
                  {tr("Hapus riwayat")}
                </button>
              </div>
            </details>
          )}
          {result && result.query !== submitted && (
            <p>{tr("Bentuk dasar · {0}", result.query)}</p>
          )}
        </div>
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
                {result.entries.length > 1 && (
                  <button
                    className="hr-pill-btn"
                    aria-pressed={chosen === i}
                    disabled={saving}
                    onClick={() => {
                      setChosen(i);
                      setSaved(false);
                    }}
                  >
                    {chosen === i ? "✓ " : ""}
                    {tr("Pilih arti ini")}
                  </button>
                )}
                <div
                  className="hr-dict-scope"
                  dangerouslySetInnerHTML={{ __html: entry.html }}
                />
              </div>
            ))}
          </div>
        ) : (
          <div className="space-y-3 py-2">
            {!meaning.matched && (
              <p
                className="text-[12px] leading-relaxed"
                style={{ color: "var(--hr-text-muted)" }}
              >
                {tr("Arti untuk")} <strong>{submitted}</strong>{" "}
                {tr("tidak ditemukan di kamus lokal Anda.")}
              </p>
            )}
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
          {submitted.length > 240
            ? tr("Pilih hingga 240 karakter.")
            : result && result.entries.length > 0
              ? tr("{0} entri ditemukan", result.entries.length)
              : tr("Simpan sebagai pengingat kata")}
        </span>
        <button
          type="button"
          disabled={!canSave}
          onClick={() => void handleSaveVocab()}
          className="hr-btn-primary-sm disabled:opacity-60"
        >
          {saved && unchanged ? (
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

function ParallelText({
  original,
  translate,
}: {
  original: string;
  translate: ReturnType<typeof phrasebook>;
}) {
  const translated = useMemo(() => translate(original), [translate, original]);
  return (
    <div className="space-y-2 leading-relaxed">
      <p dir="auto">{original}</p>
      <p className="border-t pt-2" style={{ borderColor: "var(--hr-border)" }}>
        {translated.matched ? translated.text : tr("Belum ada padanan.")}
      </p>
      {translated.missing > 0 && (
        <p>
          {tr(
            "Terjemahan parsial · {0} kata tetap dalam bahasa asal.",
            translated.missing,
          )}
        </p>
      )}
    </div>
  );
}
