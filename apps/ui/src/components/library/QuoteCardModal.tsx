import { useEffect, useMemo, useRef, useState } from "react";
import { Share2, Check, ChevronLeft, ChevronRight, Copy, Download, Maximize2, Minimize2, X } from "lucide-react";
import markDark from "../../assets/brand/yomiri-mark-dark.svg?raw";
import markLight from "../../assets/brand/yomiri-mark-light.svg?raw";
import { displayAuthor, tr } from "../../lib/i18n";
import {
  templates, coverPalette, type Template, type Emphasis,
  formats,
  layoutQuote, layoutRecap, recapFooter, type ReadingRecap,
  palettes,
  renderQuote,
  type CardFormat,
  type Measure,
  type Palette,
  type QuoteCardData,
} from "../../lib/quoteCard";
import { saveBinaryExport, saveQuoteArchive, shareQuotePng } from "../../lib/tauri";
import { useYomiriStore } from "../../store/useYomiriStore";
import "./quoteCard.css";

export type { QuoteCardData } from "../../lib/quoteCard";

type QuoteCardModalProps = (
  | { data: QuoteCardData; recap?: never }
  | { recap: ReadingRecap; data?: never }
) & {
  onClose: () => void;
  onStatus?: (msg: string) => void;
}

async function loadCover(url: string) {
  const response = await fetch(url);
  if (!response.ok) return null;
  const image = await createImageBitmap(await response.blob());
  try {
    const canvas = document.createElement("canvas");
    const scale = Math.min(1, 600 / Math.max(image.width, image.height));
    canvas.width = Math.max(1, Math.round(image.width * scale));
    canvas.height = Math.max(1, Math.round(image.height * scale));
    const context = canvas.getContext("2d");
    if (!context) return null;
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    const png = canvas.toDataURL("image/png");
    canvas.width = canvas.height = 36;
    context.drawImage(image, 0, 0, 36, 36);
    return { png, colours: coverPalette(context.getImageData(0, 0, 36, 36).data) };
  } finally {
    image.close();
  }
}

function base64(blob: Blob) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",")[1]);
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });
}

async function rasterize(svg: string, w: number, h: number) {
  const image = new Image();
  image.src = svg;
  await image.decode();
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const context = canvas.getContext("2d");
  if (!context) throw new Error("Canvas unavailable");
  context.drawImage(image, 0, 0, w, h);
  return new Promise<Blob>((resolve, reject) => {
    canvas.toBlob((blob) => {
      canvas.width = canvas.height = 1;
      if (blob) resolve(blob);
      else reject(new Error("PNG encoding failed"));
    }, "image/png");
  });
}

function Toggle({ label, checked, onChange }: {
  label: string;
  checked: boolean;
  onChange: (value: boolean) => void;
}) {
  return (
    <label className="flex min-h-10 cursor-pointer items-center justify-between gap-3">
      {label}
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={label}
        onClick={() => onChange(!checked)}
        className="hr-switch"
      >
        <span className="hr-switch-thumb" />
      </button>
    </label>
  );
}

export function QuoteCardModal({ data: quote, recap, onClose, onStatus }: QuoteCardModalProps) {
  const [includeBook, setIncludeBook] = useState(false);
  const data = recap ? recapFooter(recap, includeBook) : quote!;
  const theme = useYomiriStore((s) => s.theme);
  const [palette, setPalette] = useState<Palette>(() =>
    theme === "obsidian_dark" ? "Obsidian" : theme === "warm_sepia" ? "Sepia" : "Editorial",
  );
  const [format, setFormat] = useState<CardFormat>("4:5");
  const [showNote, setShowNote] = useState(false);
  const [showCover, setShowCover] = useState(!recap);
  const [showProgress, setShowProgress] = useState(false);
  const [scale, setScale] = useState(1);
  const [page, setPage] = useState(0);
  const [expanded, setExpanded] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [art, setCover] = useState<Awaited<ReturnType<typeof loadCover>>>(null);
  const [adaptive, setAdaptive] = useState(false);
  const [template, setTemplate] = useState<Template>("Editorial");
  const [input, setInput] = useState("");
  const [emphasis, setEmphasis] = useState<Emphasis>("marker");
  const android = useYomiriStore(s => s.appInfo?.platform === "android");
  const start = useRef<{ x: number; y: number } | null>(null);
  const swiped = useRef(false);
  const colours = adaptive && art ? art.colours : palettes[palette];
  const cover = data.coverUrl && showCover && art ? art.png : null;
  const style = (template === "Bookish" || template === "Cinematic") && !cover ? "Editorial" : template;
  const phrase = data.quote.includes(input.trim()) ? input.trim() : "";
  const bold = !!phrase && emphasis === "bold";
  const dialog = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const modal = dialog.current!;
    modal.showModal();
    return () => modal.close();
  }, []);

  useEffect(() => {
    let active = true;
    setCover(null);
    if (data.coverUrl) {
      void loadCover(data.coverUrl).catch(() => null).then((value) => {
        if (active) setCover(value);
      });
    }
    return () => { active = false; };
  }, [data.coverUrl]);

  const measure = useMemo<Measure>(() => {
    const ctx = document.createElement("canvas").getContext("2d")!;
    return (font, text) => {
      ctx.font = font;
      return ctx.measureText(text).width;
    };
  }, []);
  const note = showNote ? data.noteContent ?? "" : "";
  const layout = useMemo(
    () => recap ? layoutRecap(format, recap, measure, style) : layoutQuote(format, data.quote, note, measure, style, bold),
    [format, recap, data.quote, note, measure, style, bold],
  );
  const { w, h, slides } = layout;
  const index = Math.min(page, slides.length - 1);
  const renderSlide = (index: number) => renderQuote(layout, {
    recapSlide: recap?.slides[index],
    data: recap ? data : { ...data, bookAuthor: displayAuthor(data.bookAuthor) },
    palette,
    showProgress,
    cover, colours, phrase, emphasis,
    stamp: colours.dark ? markDark : markLight,
    index,
  }, measure);
  const svg = renderSlide(index);
  const src = useMemo(() => "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg), [svg]);
  const pixels = `${w * scale} × ${h * scale} px`;
  const label = w > h ? tr("Lanskap") : w === h ? tr("Kotak") : h === 1920 ? tr("Story") : tr("Potret");
  const multiple = slides.length > 1;

  useEffect(() => { setMessage(""); }, [src, scale]);

  async function output(action: "png" | "svg" | "copy" | "zip" | "share") {
    if (busy) return;
    setBusy(true);
    setMessage("");
    function notify(msg: string) {
      setMessage(msg);
      onStatus?.(msg);
    }
    try {
      const active = () => !!dialog.current?.open;
      if (action === "zip") {
        const payload: string[] = [];
        let total = 0;
        const tooLarge = tr("Berkas terlalu besar. Kurangi resolusi atau simpan per slide.");
        if (slides.length > 100) { notify(tooLarge); return; }
        for (let i = 0; i < slides.length; i++) {
          setMessage(tr("Menyiapkan slide {0} dari {1}…", i + 1, slides.length));
          const url = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(renderSlide(i));
          const item = await base64(await rasterize(url, w * scale, h * scale));
          total += item.length;
          if (total > 32 * 1024 * 1024 || item.length > 16 * 1024 * 1024) { notify(tooLarge); return; }
          if (!active()) return;
          payload.push(item);
        }
        if (await saveQuoteArchive(payload)) notify(tr("Semua slide disimpan."));
        else setMessage("");
        return;
      }
      if (action === "share") {
        const png = await base64(await rasterize(src, w * scale, h * scale));
        if (active()) await shareQuotePng(png);
        return;
      }
      if (action === "copy") {
        try {
          const png = await rasterize(src, w * scale, h * scale);
          if (!active()) return;
          await navigator.clipboard.write([new ClipboardItem({ "image/png": png })]);
          notify(tr("Gambar kartu disalin."));
        } catch {
          if (!active()) return;
          if (recap) { notify(tr("Gambar tidak bisa disalin. Coba simpan PNG.")); return; }
          await navigator.clipboard.writeText(`“${data.quote}” — ${data.bookTitle}`);
          notify(tr("Teks kutipan disalin ke clipboard."));
        }
        return;
      }
      const blob = action === "svg"
        ? new Blob([svg], { type: "image/svg+xml" })
        : await rasterize(src, w * scale, h * scale);
      const title = recap ? "Yomiri" : data.bookTitle.replace(/[^a-zA-Z0-9_-]/g, "_").slice(0, 32) || "Yomiri";
      const factor = action === "png" ? scale : 1;
      const suffix = multiple ? "_" + String(index + 1).padStart(2, "0") : "";
      const payload = await base64(blob);
      if (!active()) return;
      const saved = await saveBinaryExport(
        `${title}_${recap ? "recap" : "quote"}_${w * factor}x${h * factor}${suffix}.${action}`,
        action,
        payload,
      );
      if (saved) {
        notify(recap ? tr("Rekap disimpan.") : action === "svg"
          ? tr("Kartu kutipan SVG vektor berhasil disimpan.")
          : tr("Kartu kutipan PNG ({0}x) berhasil disimpan.", scale));
      }
    } catch {
      notify(tr("Kartu gagal diekspor. Coba simpan PNG dengan resolusi lebih rendah."));
    } finally {
      setBusy(false);
    }
  }

  return (
    <dialog
      ref={dialog}
      className="hr-quote-dialog hr-popover" data-recap={!!recap}
      aria-labelledby="hr-quote-title"
      onClose={() => { if (!dialog.current?.open) onClose(); }}
      data-expanded={expanded}
      onCancel={(event) => {
        event.preventDefault();
        if (busy) return;
        if (expanded) setExpanded(false);
        else onClose();
      }}
      onClick={(event) => { if (!busy && event.target === event.currentTarget) onClose(); }}
      onKeyDown={(event) => {
        event.stopPropagation();
        if (!recap || !multiple || busy || !(event.target instanceof HTMLButtonElement)) return;
        if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
          event.preventDefault();
          setPage(Math.max(0, Math.min(slides.length - 1, index + (event.key === "ArrowLeft" ? -1 : 1))));
        }
      }}
    >
      <header className="flex items-center justify-between gap-3 px-5 py-2">
        <h2 id="hr-quote-title" className="text-sm font-semibold">{recap ? tr("Kartu rekap") : tr("Kartu Kutipan")}</h2>
        <button type="button" className="hr-icon-btn ml-auto"
          aria-label={expanded ? tr("Perkecil pratinjau") : tr("Perbesar pratinjau")}
          aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>
          {expanded ? <Minimize2 size={16} /> : <Maximize2 size={16} />}
        </button>
        <button type="button" aria-label={tr("Tutup")} className="hr-icon-btn" disabled={busy} onClick={onClose}>
          <X size={18} />
        </button>
      </header>

      <section inert={busy} className="hr-quote-stage" aria-label={tr("Pratinjau")}>
        <button type="button" className="hr-quote-preview"
          style={{ touchAction: "pan-y" }}
          onPointerDown={(e) => {
            swiped.current = false;
            start.current = { x: e.clientX, y: e.clientY };
            e.currentTarget.setPointerCapture(e.pointerId);
          }}
          onPointerCancel={() => { start.current = null; }}
          onPointerUp={e => {
            if (!multiple || !start.current) return;
            const dx = e.clientX - start.current.x;
            const dy = e.clientY - start.current.y;
            start.current = null;
            if (Math.abs(dx) > 40 && Math.abs(dx) > Math.abs(dy) * 1.5) {
              swiped.current = true;
              setPage(Math.max(0, Math.min(slides.length - 1, index + (dx < 0 ? 1 : -1))));
            }
          }}
          aria-label={expanded ? tr("Perkecil pratinjau") : tr("Perbesar pratinjau")}
          aria-description={recap ? slides[index].quote.join(" · ") : undefined}
          aria-expanded={expanded} onClick={() => { if (!swiped.current) setExpanded(!expanded); swiped.current = false; }}>
          <img key={index} draggable={false} src={src} alt={slides[index].quote.join(" ") || slides[index].note.join(" ")} />
        </button>
        {multiple && (
          <div className="flex items-center justify-center gap-2 text-xs tabular-nums">
            <button type="button" className="hr-icon-btn" aria-label={tr("Slide sebelumnya")}
              disabled={!index} onClick={() => setPage(index - 1)}>
              <ChevronLeft size={17} />
            </button>
            <span aria-live="polite">{tr("Slide {0} dari {1}", index + 1, slides.length)}{recap && <span className="sr-only"> · {slides[index].quote.join(" · ")}</span>}</span>
            <button type="button" className="hr-icon-btn" aria-label={tr("Slide berikutnya")}
              disabled={index === slides.length - 1} onClick={() => setPage(index + 1)}>
              <ChevronRight size={17} />
            </button>
          </div>
        )}
      </section>

      <div className="hr-quote-settings hr-no-scrollbar" hidden={expanded}>
        {recap?.featured && (
          <div>
            <Toggle label={tr("Sertakan judul buku")} checked={includeBook}
              onChange={value => { setIncludeBook(value); setAdaptive(false); setShowCover(false); setTemplate("Editorial"); }} />
            {includeBook && art && <Toggle label={tr("Tampilkan sampul buku")} checked={showCover} onChange={setShowCover} />}
            <p className="text-xs text-[var(--hr-text-muted)]">{tr("Pilihan berlaku untuk semua slide. Isi catatan tetap pribadi.")}</p>
          </div>
        )}
        <fieldset>
          <legend className="sr-only">{tr("Rasio aspek")}</legend>
          <div className="mb-3 flex flex-wrap items-baseline justify-between gap-1">
            <span className="font-medium">{label}</span>
            <span className="tabular-nums text-[var(--hr-text-muted)]">{pixels}</span>
          </div>
          <div className="hr-segment-full">
            {formats.map((ratio) => (
              <button
                key={ratio}
                type="button"
                className="hr-segment-btn"
                data-active={format === ratio}
                aria-pressed={format === ratio}
                onClick={() => { setFormat(ratio); setPage(0); }}
              >
                <span className="hr-quote-format" aria-hidden="true"
                  style={{ aspectRatio: ratio === "auto" ? "1" : ratio.replace(":", "/") }} />
                {ratio === "auto" ? "Auto" : ratio}
              </button>
            ))}
          </div>
        </fieldset>

        <fieldset>
          <legend className="mb-3 w-full font-medium">
            {tr("Tema kartu")}
            <span className="float-right font-normal text-[var(--hr-text-muted)]">{adaptive && art ? tr("Warna sampul") : palette}</span>
          </legend>
          <div className="flex justify-between gap-1">
            {(Object.keys(palettes) as Palette[]).map((name) => (
              <button
                key={name}
                type="button"
                title={name}
                aria-label={name}
                aria-pressed={!adaptive && palette === name}
                className="hr-quote-swatch"
                style={{ backgroundColor: palettes[name].paper, color: palettes[name].ink }}
                onClick={() => { setAdaptive(false); setPalette(name); }}
              >
                {!adaptive && palette === name && <Check size={16} />}
              </button>
            ))}
          </div>
          {art && <Toggle label={tr("Warna sampul")} checked={adaptive} onChange={setAdaptive} />}
        </fieldset>

        <div>
          <label className="flex items-center justify-between gap-2 font-medium">
            {tr("Tata letak")}
            <select className="hr-select h-9 px-2" value={style} onChange={e => {
              setTemplate(e.target.value as Template); setPage(0);
            }}>
              {templates.map(t => <option key={t} disabled={!cover && (t === "Bookish" || t === "Cinematic")}>{t}</option>)}
            </select>
          </label>
          {!recap && <details className="mt-3">
            <summary className="cursor-pointer py-1">{tr("Penekanan")}</summary>
            <input className="hr-input my-2 h-9 w-full px-2" value={input} maxLength={160}
              onChange={e => setInput(e.target.value)} placeholder={tr("Tulis frasa dari kutipan")} />
            {input.trim() && !phrase && <p className="mb-2 text-xs">{tr("Frasa tidak ditemukan.")}</p>}
            <select className="hr-select h-9 w-full px-2" aria-label={tr("Penekanan")} value={emphasis} onChange={e => setEmphasis(e.target.value as Emphasis)}>
              <option value="marker">{tr("Penanda")}</option>
              <option value="bold">{tr("Tebal")}</option>
              <option value="italic">{tr("Miring")}</option>
              <option value="underline">{tr("Garis bawah")}</option>
            </select>
          </details>}
        </div>

        <div>
          {data.noteContent?.trim() && (
            <Toggle label={tr("Sertakan catatan pribadi")} checked={showNote}
              onChange={(value) => { setShowNote(value); setPage(0); }} />
          )}
          {!recap && art && <Toggle label={tr("Tampilkan sampul buku")} checked={showCover} onChange={setShowCover} />}
          {Number.isFinite(data.percentage) && (
            <Toggle label={tr("Tampilkan progres")} checked={showProgress} onChange={setShowProgress} />
          )}
          <div className="mt-2 flex flex-wrap items-center justify-between gap-2">
            <span>{tr("Resolusi PNG")}</span>
            <div className="hr-segment">
              {[1, 2, 3].map((value) => (
                <button key={value} type="button" className="hr-segment-btn"
                  data-active={scale === value} aria-pressed={scale === value}
                  onClick={() => setScale(value)}>
                  {value}×
                </button>
              ))}
            </div>
          </div>
        </div>
      </div>

      <footer className="hr-quote-actions">
        {message && <p role="status" className="mb-2 text-xs">{message}</p>}
        <div className="flex items-center gap-2">
          <button type="button" disabled={busy} onClick={() => void output("png")}
            className="hr-btn-primary flex-1">
            <Download size={16} />
            {multiple ? tr("Simpan slide {0}", index + 1) : tr("Simpan PNG")}
          </button>
          <button type="button" disabled={busy} onClick={() => void output("svg")}
            title={tr("Simpan SVG")} aria-label={tr("Simpan SVG")} className="hr-pill-btn">SVG</button>
          <button type="button" disabled={busy} onClick={() => void output("copy")}
            title={tr("Salin ke Clipboard")} aria-label={tr("Salin ke Clipboard")} className="hr-icon-btn">
            <Copy size={16} />
          </button>
        </div>
        {(multiple || android) && <div className="mt-1 flex gap-2">
          {multiple && <button type="button" className="hr-pill-btn flex-1" disabled={busy}
            onClick={() => void output("zip")}>{tr("Simpan semua (ZIP)")}</button>}
          {android && <button type="button" className="hr-pill-btn flex-1" disabled={busy}
            onClick={() => void output("share")}><Share2 size={15} />{tr("Bagikan")}</button>}
        </div>}
      </footer>
    </dialog>
  );
}
