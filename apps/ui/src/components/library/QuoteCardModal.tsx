import { displayAuthor, tr } from "../../lib/i18n";
import { useEffect, useMemo, useRef, useState } from "react";
import { Copy, Download, X } from "lucide-react";
import yomiriMarkDark from "../../assets/brand/yomiri-mark-dark.svg";
import yomiriMarkLight from "../../assets/brand/yomiri-mark-light.svg";
import { saveBinaryExport } from "../../lib/tauri";

export interface QuoteCardData {
  quote: string;
  noteContent?: string;
  bookTitle: string;
  bookAuthor: string;
  chapterTitle?: string;
  percentage?: number;
  coverUrl?: string | null;
}

interface QuoteCardModalProps {
  data: QuoteCardData;
  onClose: () => void;
  onStatus?: (msg: string) => void;
}

type CardTemplateId =
  | "obsidian_studio"
  | "ivory_editorial"
  | "warm_parchment"
  | "midnight_gradient"
  | "sage_minimal";

type AspectRatioId = "1:1" | "4:5" | "16:9" | "auto";

interface CardTemplate {
  id: CardTemplateId;
  name: string;
  bg: string;
  bgEnd?: string;
  cardBg: string;
  text: string;
  muted: string;
  accent: string;
  border: string;
}

const TEMPLATES: CardTemplate[] = [
  {
    id: "obsidian_studio",
    name: "Obsidian",
    bg: "#141416",
    bgEnd: "#202023",
    cardBg: "#18181a",
    text: "#ececef",
    muted: "#9a9aa2",
    accent: "#d9b36c",
    border: "#2e2e33",
  },
  {
    id: "ivory_editorial",
    name: "Editorial",
    bg: "#f5f4f0",
    bgEnd: "#eae7df",
    cardBg: "#ffffff",
    text: "#1e2024",
    muted: "#646974",
    accent: "#8a6a2f",
    border: "#d8dce3",
  },
  {
    id: "warm_parchment",
    name: "Sepia",
    bg: "#efe6d5",
    bgEnd: "#e3d4bc",
    cardBg: "#f8f2e7",
    text: "#32261c",
    muted: "#735f4d",
    accent: "#9b6c39",
    border: "#d4c3aa",
  },
  {
    id: "midnight_gradient",
    name: "Graphite",
    bg: "#1c1f24",
    bgEnd: "#282c34",
    cardBg: "rgba(33, 37, 43, 0.9)",
    text: "#e5e9f0",
    muted: "#9aa3b2",
    accent: "#c8cbd2",
    border: "rgba(255, 255, 255, 0.14)",
  },
  {
    id: "sage_minimal",
    name: "Sage",
    bg: "#dfe9df",
    bgEnd: "#cddccd",
    cardBg: "#f2f7f2",
    text: "#1d2e21",
    muted: "#536958",
    accent: "#3f7d4d",
    border: "#bed0bf",
  },
];

function wrapLines(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
  maxLines: number,
): string[] {
  const words = text.replace(/\s+/g, " ").trim().split(" ");
  const lines: string[] = [];
  let cur = "";
  for (const word of words) {
    const test = cur ? `${cur} ${word}` : word;
    if (ctx.measureText(test).width <= maxWidth) {
      cur = test;
    } else {
      if (cur) lines.push(cur);
      cur = word;
      if (lines.length >= maxLines - 1) break;
    }
  }
  if (cur && lines.length < maxLines) lines.push(cur);
  if (lines.length === maxLines && words.length > 0) {
    const last = lines[maxLines - 1];
    if (!text.trim().endsWith(last)) {
      lines[maxLines - 1] = `${last.slice(0, Math.max(0, last.length - 1))}…`;
    }
  }
  return lines;
}

function escapeXml(s: string): string {
  return s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function getDimensions(
  aspect: AspectRatioId,
  quoteLen: number,
): { w: number; h: number } {
  if (aspect === "1:1") return { w: 900, h: 900 };
  if (aspect === "4:5") return { w: 900, h: 1125 };
  if (aspect === "16:9") return { w: 1200, h: 675 };
  const autoH = Math.max(
    640,
    Math.min(1260, 560 + Math.ceil(quoteLen / 55) * 44),
  );
  return { w: 900, h: autoH };
}

async function loadImageSafe(
  url: string,
): Promise<{ img: HTMLImageElement; dataUrl: string } | null> {
  try {
    const resp = await fetch(url);
    if (!resp.ok) return null;
    const blob = await resp.blob();
    const dataUrl = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result));
      reader.onerror = () => reject(new Error("read failed"));
      reader.readAsDataURL(blob);
    });
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image();
      el.onload = () => resolve(el);
      el.onerror = () => reject(new Error("img failed"));
      el.src = dataUrl;
    });
    return { img, dataUrl };
  } catch {
    return null;
  }
}

export function QuoteCardModal({
  data,
  onClose,
  onStatus,
}: QuoteCardModalProps) {
  const [templateId, setTemplateId] =
    useState<CardTemplateId>("obsidian_studio");
  const [aspect, setAspect] = useState<AspectRatioId>("4:5");
  const [showNote, setShowNote] = useState(Boolean(data.noteContent?.trim()));
  const [showCover, setShowCover] = useState(Boolean(data.coverUrl));
  const [showProgress, setShowProgress] = useState(true);
  const [scaleExport, setScaleExport] = useState<2 | 3>(2);
  const [exporting, setExporting] = useState(false);
  const [coverAsset, setCoverAsset] = useState<{
    img: HTMLImageElement;
    dataUrl: string;
  } | null>(null);

  const canvasHelperRef = useRef<HTMLCanvasElement | null>(null);
  const tpl = useMemo(
    () => TEMPLATES.find((t) => t.id === templateId) ?? TEMPLATES[0],
    [templateId],
  );

  useEffect(() => {
    let cancelled = false;
    if (!data.coverUrl) {
      setCoverAsset(null);
      return;
    }
    void loadImageSafe(data.coverUrl).then((asset) => {
      if (!cancelled) setCoverAsset(asset);
    });
    return () => {
      cancelled = true;
    };
  }, [data.coverUrl]);

  const brandUrl =
    tpl.id === "obsidian_studio" || tpl.id === "midnight_gradient"
      ? yomiriMarkDark
      : yomiriMarkLight;

  const effectiveShowCover = showCover && Boolean(coverAsset);

  const renderToCanvas = async (scale: number): Promise<HTMLCanvasElement> => {
    const brand = await loadImageSafe(brandUrl);
    const { w, h } = getDimensions(aspect, data.quote.length);
    const canvas = document.createElement("canvas");
    canvas.width = w * scale;
    canvas.height = h * scale;
    const ctx = canvas.getContext("2d")!;
    ctx.scale(scale, scale);

    // Background gradient
    const grad = ctx.createLinearGradient(0, 0, w, h);
    grad.addColorStop(0, tpl.bg);
    grad.addColorStop(1, tpl.bgEnd || tpl.bg);
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, w, h);

    // Inner framed card
    const pad = 64;
    const cw = w - pad * 2;
    const ch = h - pad * 2;
    ctx.fillStyle = tpl.cardBg;
    ctx.strokeStyle = tpl.border;
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.roundRect(pad, pad, cw, ch, 20);
    ctx.fill();
    ctx.stroke();

    // Accent bar + large opening quote mark
    ctx.fillStyle = tpl.accent;
    ctx.fillRect(pad + 44, pad + 48, 48, 4);
    ctx.font = "700 64px Georgia, serif";
    ctx.fillText("“", pad + 42, pad + 114);

    // Main quote body
    const fontSize =
      data.quote.length > 260 ? 28 : data.quote.length > 140 ? 33 : 38;
    ctx.fillStyle = tpl.text;
    ctx.font = `400 ${fontSize}px Georgia, Literata, serif`;
    const quoteLines = wrapLines(
      ctx,
      data.quote,
      cw - 96,
      aspect === "16:9" ? 6 : 10,
    );
    let y = pad + 150;
    const lineH = fontSize * 1.48;
    for (const line of quoteLines) {
      ctx.fillText(line, pad + 48, y);
      y += lineH;
    }

    // Optional personal note
    if (showNote && data.noteContent?.trim()) {
      y += 18;
      ctx.font = "italic 22px Inter, 'Segoe UI', sans-serif";
      const noteLines = wrapLines(ctx, data.noteContent.trim(), cw - 118, 3);
      const barHeight = Math.max(36, noteLines.length * 30 + 6);
      ctx.fillStyle = tpl.accent;
      ctx.fillRect(pad + 48, y - 10, 3, barHeight);
      ctx.fillStyle = tpl.muted;
      for (const nLine of noteLines) {
        ctx.fillText(nLine, pad + 64, y + 12);
        y += 30;
      }
    }

    // Footer metadata + optional mini book cover
    const footY = pad + ch - 78;
    ctx.strokeStyle = tpl.border;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(pad + 48, footY - 26);
    ctx.lineTo(pad + cw - 48, footY - 26);
    ctx.stroke();

    let textStartX = pad + 48;
    if (effectiveShowCover && coverAsset) {
      const covW = 46;
      const covH = 64;
      const covX = pad + 48;
      const covY = footY - 12;
      ctx.save();
      ctx.beginPath();
      ctx.roundRect(covX, covY, covW, covH, 6);
      ctx.clip();
      ctx.drawImage(coverAsset.img, covX, covY, covW, covH);
      ctx.restore();
      ctx.strokeStyle = tpl.border;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.roundRect(covX, covY, covW, covH, 6);
      ctx.stroke();
      textStartX = covX + covW + 18;
    }

    ctx.fillStyle = tpl.text;
    ctx.font = "600 22px Inter, 'Segoe UI', sans-serif";
    ctx.fillText(data.bookTitle.slice(0, 48), textStartX, footY + 12);

    ctx.fillStyle = tpl.muted;
    ctx.font = "400 18px Inter, 'Segoe UI', sans-serif";
    const metaParts = [displayAuthor(data.bookAuthor)];
    if (data.chapterTitle) metaParts.push(data.chapterTitle.slice(0, 28));
    if (showProgress && typeof data.percentage === "number") {
      metaParts.push(`${data.percentage.toFixed(1)}%`);
    }
    ctx.fillText(
      metaParts.join(" · "),
      textStartX,
      footY + 40,
      pad + cw - 160 - textStartX,
    );

    // Brand signature
    ctx.fillStyle = tpl.accent;
    ctx.font = "italic 600 18px Georgia, serif";
    const sig = "Yomiri";
    const sigW = ctx.measureText(sig).width;
    if (brand) {
      ctx.drawImage(brand.img, pad + cw - 78 - sigW, footY + 21, 24, 24);
    }
    ctx.fillText(sig, pad + cw - 48 - sigW, footY + 40);

    return canvas;
  };

  const buildSvgString = async (): Promise<string> => {
    const brand = await loadImageSafe(brandUrl);
    const { w, h } = getDimensions(aspect, data.quote.length);
    const pad = 64;
    const cw = w - pad * 2;
    const ch = h - pad * 2;
    const measureCanvas =
      canvasHelperRef.current ?? document.createElement("canvas");
    canvasHelperRef.current = measureCanvas;
    const ctx = measureCanvas.getContext("2d")!;
    const fontSize =
      data.quote.length > 260 ? 28 : data.quote.length > 140 ? 33 : 38;
    ctx.font = `400 ${fontSize}px Georgia, serif`;
    const lines = wrapLines(
      ctx,
      data.quote,
      cw - 96,
      aspect === "16:9" ? 6 : 10,
    );

    const lineH = fontSize * 1.48;
    const lineSvg = lines
      .map(
        (line, i) =>
          `<text x="${pad + 48}" y="${pad + 150 + i * lineH}" fill="${tpl.text}" font-family="Georgia, serif" font-size="${fontSize}">${escapeXml(line)}</text>`,
      )
      .join("\n  ");

    let noteSvg = "";
    if (showNote && data.noteContent?.trim()) {
      ctx.font = "italic 22px Inter, 'Segoe UI', sans-serif";
      const noteLines = wrapLines(ctx, data.noteContent.trim(), cw - 118, 3);
      const noteStartY = pad + 150 + lines.length * lineH + 18;
      const barH = Math.max(36, noteLines.length * 30 + 6);
      const noteTextEls = noteLines
        .map(
          (nLine, i) =>
            `<text x="${pad + 64}" y="${noteStartY + 12 + i * 30}" fill="${tpl.muted}" font-family="Inter, sans-serif" font-style="italic" font-size="22">${escapeXml(nLine)}</text>`,
        )
        .join("\n  ");
      noteSvg = `<rect x="${pad + 48}" y="${noteStartY - 10}" width="3" height="${barH}" fill="${tpl.accent}" />\n  ${noteTextEls}`;
    }

    const metaParts = [displayAuthor(data.bookAuthor)];
    if (data.chapterTitle) metaParts.push(data.chapterTitle.slice(0, 28));
    if (showProgress && typeof data.percentage === "number") {
      metaParts.push(`${data.percentage.toFixed(1)}%`);
    }
    const footY = pad + ch - 78;

    let coverClipDef = "";
    let coverSvg = "";
    let textStartX = pad + 48;
    if (effectiveShowCover && coverAsset) {
      const covX = pad + 48;
      const covY = footY - 12;
      coverClipDef = `<clipPath id="coverClip"><rect x="${covX}" y="${covY}" width="46" height="64" rx="6" /></clipPath>`;
      coverSvg = `<image href="${coverAsset.dataUrl}" x="${covX}" y="${covY}" width="46" height="64" preserveAspectRatio="xMidYMid slice" clip-path="url(#coverClip)" />
  <rect x="${covX}" y="${covY}" width="46" height="64" rx="6" fill="none" stroke="${tpl.border}" stroke-width="1" />`;
      textStartX = covX + 46 + 18;
    }

    return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="${tpl.bg}" />
      <stop offset="100%" stop-color="${tpl.bgEnd || tpl.bg}" />
    </linearGradient>
    ${coverClipDef}
    <clipPath id="metadata"><rect x="${textStartX}" y="${footY + 18}" width="${pad + cw - 160 - textStartX}" height="32" /></clipPath>
  </defs>
  <rect width="${w}" height="${h}" fill="url(#bg)" />
  <rect x="${pad}" y="${pad}" width="${cw}" height="${ch}" rx="20" fill="${tpl.cardBg}" stroke="${tpl.border}" stroke-width="2" />
  <rect x="${pad + 44}" y="${pad + 48}" width="48" height="4" fill="${tpl.accent}" />
  <text x="${pad + 42}" y="${pad + 114}" fill="${tpl.accent}" font-family="Georgia, serif" font-weight="700" font-size="64">“</text>
  ${lineSvg}
  ${noteSvg}
  <line x1="${pad + 48}" y1="${footY - 26}" x2="${pad + cw - 48}" y2="${footY - 26}" stroke="${tpl.border}" />
  ${coverSvg}
  <text x="${textStartX}" y="${footY + 12}" fill="${tpl.text}" font-family="Inter, sans-serif" font-weight="600" font-size="22">${escapeXml(data.bookTitle.slice(0, 48))}</text>
  <text clip-path="url(#metadata)" x="${textStartX}" y="${footY + 40}" fill="${tpl.muted}" font-family="Inter, sans-serif" font-size="18">${escapeXml(metaParts.join(" · "))}</text>
  ${brand ? `<image href="${brand.dataUrl}" x="${pad + cw - 138}" y="${footY + 21}" width="24" height="24" />` : ""}
  <text x="${pad + cw - 48}" y="${footY + 40}" text-anchor="end" fill="${tpl.accent}" font-family="Georgia, serif" font-style="italic" font-weight="600" font-size="18">Yomiri</text>
</svg>`;
  };

  const handleExportPng = async () => {
    setExporting(true);
    try {
      const canvas = await renderToCanvas(scaleExport);
      const dataUrl = canvas.toDataURL("image/png");
      const base64 = dataUrl.split(",")[1] ?? "";
      const safeName =
        data.bookTitle.replace(/[^a-zA-Z0-9_-]/g, "_").slice(0, 32) || "quote";
      const saved = await saveBinaryExport(
        `${safeName}_quote.png`,
        "png",
        base64,
      );
      if (saved) {
        onStatus?.(
          tr("Kartu kutipan PNG ({0}x) berhasil disimpan.", scaleExport),
        );
      }
    } finally {
      setExporting(false);
    }
  };

  const handleExportSvg = async () => {
    setExporting(true);
    try {
      const svg = await buildSvgString();
      const base64 = btoa(unescape(encodeURIComponent(svg)));
      const safeName =
        data.bookTitle.replace(/[^a-zA-Z0-9_-]/g, "_").slice(0, 32) || "quote";
      const saved = await saveBinaryExport(
        `${safeName}_quote.svg`,
        "svg",
        base64,
      );
      if (saved) {
        onStatus?.(tr("Kartu kutipan SVG vektor berhasil disimpan."));
      }
    } finally {
      setExporting(false);
    }
  };

  const handleCopyPng = async () => {
    try {
      const canvas = await renderToCanvas(2);
      const blob = await new Promise<Blob | null>((resolve) =>
        canvas.toBlob(resolve, "image/png"),
      );
      if (blob && navigator.clipboard && "ClipboardItem" in window) {
        const ItemCtor = window.ClipboardItem;
        await navigator.clipboard.write([new ItemCtor({ "image/png": blob })]);
        onStatus?.(tr("Gambar kartu kutipan disalin ke clipboard."));
        return;
      }
      await navigator.clipboard.writeText(
        `“${data.quote}” — ${data.bookTitle}`,
      );
      onStatus?.(tr("Teks kutipan disalin ke clipboard."));
    } catch {
      await navigator.clipboard.writeText(
        `“${data.quote}” — ${data.bookTitle}`,
      );
      onStatus?.(tr("Teks kutipan disalin ke clipboard."));
    }
  };

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 flex items-center justify-center p-3 backdrop-blur-xs sm:p-6"
      style={{ backgroundColor: "rgba(0, 0, 0, 0.56)" }}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="hr-popover flex max-h-[90vh] w-full max-w-4xl flex-col overflow-hidden"
        style={{ backgroundColor: "var(--hr-elevated)" }}
      >
        <div
          className="flex h-12 shrink-0 items-center justify-between border-b px-5"
          style={{ borderColor: "var(--hr-border-subtle)" }}
        >
          <span className="text-sm font-semibold">{tr("Kartu Kutipan")}</span>
          <button
            type="button"
            onClick={onClose}
            className="hr-icon-btn"
            style={{ width: 30, height: 30 }}
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="flex min-h-0 flex-1 flex-col md:flex-row">
          {/* Live Preview Stage */}
          <div
            className="flex flex-1 items-center justify-center overflow-auto p-6"
            style={{ backgroundColor: "var(--hr-bg)" }}
          >
            <div
              className="flex flex-col justify-between rounded-2xl border p-7 shadow-xl transition-all"
              style={{
                width: aspect === "16:9" ? "440px" : "340px",
                minHeight:
                  aspect === "16:9"
                    ? "250px"
                    : aspect === "1:1"
                      ? "340px"
                      : aspect === "4:5"
                        ? "410px"
                        : "260px",
                background: `linear-gradient(135deg, ${tpl.bg}, ${tpl.bgEnd || tpl.bg})`,
                borderColor: tpl.border,
              }}
            >
              <div
                className="flex flex-1 flex-col justify-between rounded-xl border p-5"
                style={{
                  backgroundColor: tpl.cardBg,
                  borderColor: tpl.border,
                }}
              >
                <div>
                  <div
                    className="mb-2 h-1 w-8 rounded-full"
                    style={{ backgroundColor: tpl.accent }}
                  />
                  <div
                    className="font-serif text-3xl leading-none font-bold"
                    style={{ color: tpl.accent }}
                  >
                    “
                  </div>
                  <p
                    className="mt-1 font-serif text-sm leading-relaxed"
                    style={{ color: tpl.text }}
                  >
                    {data.quote}
                  </p>
                  {showNote && data.noteContent?.trim() && (
                    <p
                      className="mt-3 border-l-2 pl-2.5 text-xs italic"
                      style={{ borderColor: tpl.accent, color: tpl.muted }}
                    >
                      {data.noteContent}
                    </p>
                  )}
                </div>

                <div
                  className="mt-4 flex items-center justify-between gap-2.5 border-t pt-3"
                  style={{ borderColor: tpl.border }}
                >
                  <div className="flex min-w-0 items-center gap-2.5">
                    {effectiveShowCover && coverAsset && (
                      <img
                        src={coverAsset.dataUrl}
                        alt={data.bookTitle}
                        className="h-11 w-8 shrink-0 rounded-md border object-cover"
                        style={{ borderColor: tpl.border }}
                      />
                    )}
                    <div className="min-w-0">
                      <div
                        className="truncate text-xs font-semibold"
                        style={{ color: tpl.text }}
                      >
                        {data.bookTitle}
                      </div>
                      <div
                        className="truncate text-[10px] tabular-nums"
                        style={{ color: tpl.muted }}
                      >
                        {displayAuthor(data.bookAuthor)}
                        {showProgress && typeof data.percentage === "number"
                          ? ` · ${data.percentage.toFixed(1)}%`
                          : ""}
                      </div>
                    </div>
                  </div>
                  <span
                    className="ml-2 inline-flex shrink-0 items-center gap-1.5 text-xs font-semibold italic"
                    style={{
                      fontFamily:
                        '"Iowan Old Style", "Palatino Linotype", Georgia, serif',
                      color: tpl.accent,
                    }}
                  >
                    <img
                      src={brandUrl}
                      alt=""
                      aria-hidden="true"
                      width={18}
                      height={18}
                      className="shrink-0 object-contain"
                    />
                    <span>Yomiri</span>
                  </span>
                </div>
              </div>
            </div>
          </div>

          {/* Right Controls */}
          <div
            className="flex w-full shrink-0 flex-col justify-between gap-5 border-t p-5 text-xs md:w-72 md:border-t-0 md:border-l"
            style={{
              backgroundColor: "var(--hr-surface)",
              borderColor: "var(--hr-border-subtle)",
            }}
          >
            <div className="space-y-5">
              <div>
                <div
                  className="mb-2 text-xs font-medium"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {tr("Tema kartu")}
                </div>
                <div className="grid grid-cols-2 gap-2">
                  {TEMPLATES.map((t) => {
                    const active = templateId === t.id;
                    return (
                      <button
                        key={t.id}
                        type="button"
                        onClick={() => setTemplateId(t.id)}
                        className="rounded-xl px-3 py-2 text-left text-xs font-medium transition-all"
                        style={{
                          backgroundColor: t.bg,
                          color: t.text,
                          boxShadow: active
                            ? "0 0 0 2px var(--hr-surface), 0 0 0 3.5px var(--hr-text)"
                            : `inset 0 0 0 1px ${t.border}`,
                        }}
                      >
                        {t.name}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div>
                <div
                  className="mb-2 text-xs font-medium"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {tr("Rasio aspek")}
                </div>
                <div className="hr-segment-full">
                  {(["1:1", "4:5", "16:9", "auto"] as AspectRatioId[]).map(
                    (r) => (
                      <button
                        key={r}
                        type="button"
                        onClick={() => setAspect(r)}
                        className="hr-segment-btn px-1 text-[11px]"
                        data-active={aspect === r}
                      >
                        {r}
                      </button>
                    ),
                  )}
                </div>
              </div>

              <div className="space-y-2.5">
                {data.noteContent?.trim() && (
                  <div className="flex items-center justify-between gap-3 text-xs">
                    <span>{tr("Sertakan catatan pribadi")}</span>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={showNote}
                      aria-label={tr("Sertakan catatan pribadi")}
                      onClick={() => setShowNote((v) => !v)}
                      className="hr-switch"
                    >
                      <span className="hr-switch-thumb" />
                    </button>
                  </div>
                )}
                {coverAsset && (
                  <div className="flex items-center justify-between gap-3 text-xs">
                    <span>{tr("Tampilkan sampul buku")}</span>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={showCover}
                      aria-label={tr("Tampilkan sampul buku")}
                      onClick={() => setShowCover((v) => !v)}
                      className="hr-switch"
                    >
                      <span className="hr-switch-thumb" />
                    </button>
                  </div>
                )}
                <div className="flex items-center justify-between gap-3 text-xs">
                  <span>{tr("Tampilkan progres (%)")}</span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={showProgress}
                    aria-label={tr("Tampilkan progres")}
                    onClick={() => setShowProgress((v) => !v)}
                    className="hr-switch"
                  >
                    <span className="hr-switch-thumb" />
                  </button>
                </div>
                <div className="flex items-center justify-between pt-1">
                  <span style={{ color: "var(--hr-text-muted)" }}>
                    {tr("Resolusi PNG")}
                  </span>
                  <div className="hr-segment">
                    {([2, 3] as const).map((s) => (
                      <button
                        key={s}
                        type="button"
                        onClick={() => setScaleExport(s)}
                        className="hr-segment-btn h-6 px-2.5 text-[11px]"
                        data-active={scaleExport === s}
                      >
                        {s}x
                      </button>
                    ))}
                  </div>
                </div>
              </div>
            </div>

            <div className="space-y-2">
              <button
                type="button"
                disabled={exporting}
                onClick={() => void handleExportPng()}
                className="hr-btn-primary-sm w-full disabled:opacity-50"
              >
                <Download className="h-3.5 w-3.5" />
                <span>
                  {tr("Simpan PNG (")}
                  {scaleExport}x)
                </span>
              </button>
              <button
                type="button"
                disabled={exporting}
                onClick={() => void handleExportSvg()}
                className="hr-pill-btn w-full disabled:opacity-50"
                style={{
                  backgroundColor: "var(--hr-bg)",
                  color: "var(--hr-text)",
                }}
              >
                <Download className="h-3.5 w-3.5" />
                <span>{tr("Simpan SVG")}</span>
              </button>
              <button
                type="button"
                onClick={() => void handleCopyPng()}
                className="hr-btn-ghost w-full"
              >
                <Copy className="h-3.5 w-3.5" />
                <span>{tr("Salin ke Clipboard")}</span>
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
