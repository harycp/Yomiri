export interface RecapSlide {
  label: string;
  value: string;
  details: [label: string, value: string][];
  bars?: number[];
  milestone?: boolean;
}

export interface ReadingRecap {
  heading: string;
  period: string;
  slides: [RecapSlide, ...RecapSlide[]];
  featured?: {title: string; subtitle: string; coverUrl?: string};
}

export interface QuoteCardData {
  quote: string;
  noteContent?: string;
  bookTitle: string;
  bookAuthor: string;
  recapHeading?: string;
  percentage?: number;
  coverUrl?: string | null;
}

export const formats = ["4:5", "9:16", "1:1", "16:9", "auto"] as const;
export type CardFormat = (typeof formats)[number];

export const palettes = {
  Editorial: { paper: "#f7f5ee", ink: "#24231f", muted: "#625f56", accent: "#886538", dark: false },
  Sepia: { paper: "#efe2ce", ink: "#35291d", muted: "#685443", accent: "#90613b", dark: false },
  Sage: { paper: "#e4ebe0", ink: "#243128", muted: "#4d6052", accent: "#4c7056", dark: false },
  Graphite: { paper: "#333332", ink: "#faf7f0", muted: "#ccc8bf", accent: "#e6d2af", dark: true },
  Obsidian: { paper: "#19191b", ink: "#f4f2ed", muted: "#bbb9b5", accent: "#daba85", dark: true },
};
export type Palette = keyof typeof palettes;

export const templates = ["Editorial", "Minimal", "Bookish", "Classic", "Signature", "Cinematic"] as const;
export type Template = (typeof templates)[number];
export type Emphasis = "bold" | "italic" | "underline" | "marker";
type Colours = (typeof palettes)[Palette];

// Quantize a small local thumbnail, giving saturated regions a slight advantage
// over white borders. Constrain paper and ink separately for legibility.
export function coverPalette(pixels: Uint8ClampedArray): Colours {
  const bins = new Map<number, { sum: number[]; count: number; score: number }>();
  let best;
  for (let i = 0; i + 3 < pixels.length; i += 4) {
    if (pixels[i + 3] < 128) continue;
    const [r,g,b] = [pixels[i],pixels[i+1],pixels[i+2]];
    const key = (r >> 5) * 64 + (g >> 5) * 8 + (b >> 5);
    const bin = bins.get(key) ?? { sum: [0,0,0], count: 0, score: 0 };
    bin.sum[0] += r; bin.sum[1] += g; bin.sum[2] += b;
    bin.count++;
    bin.score += 1 + (Math.max(r,g,b) - Math.min(r,g,b)) / 96;
    bins.set(key, bin);
    if (!best || bin.score > best.score) best = bin;
  }
  if (!best) return palettes.Editorial;
  const {sum, count} = best;
  const rgb = sum.map(v => v / count);
  const dark = rgb[0] * .21 + rgb[1] * .72 + rgb[2] * .07 < 115;
  const tint = (target: number, amount: number) => "#" + rgb.map(c =>
    Math.round(c * amount + target * (1 - amount)).toString(16).padStart(2,"0")).join("");
  return dark
    ? { paper: tint(14,.26), ink: tint(255,.03), muted: tint(248,.15), accent: tint(255,.23), dark }
    : { paper: tint(254,.12), ink: tint(18,.12), muted: tint(48,.19), accent: tint(16,.35), dark };
}

const wordmark = "'Iowan Old Style', 'Palatino Linotype', Palatino, Georgia, serif";
const serif = "Georgia, 'Times New Roman', serif";
const sans = "'Segoe UI', Arial, sans-serif";
const quoteFont = (size: number) => `400 ${size}px ${serif}`;
const noteFont = `italic 34px ${serif}`;
const titleFont = `600 36px ${sans}`;
const authorFont = `400 30px ${sans}`;
const labelFont = `400 28px ${sans}`;

export type Measure = (font: string, text: string) => number;
const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

function clean(text: string) {
  return text.replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/g, "").trim();
}

function escapeXml(text: string) {
  return clean(text).replace(/&/g, "&amp;").replace(/</g, "&lt;")
    .replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

function fitLabel(text: string, width: number, font: string, measure: Measure) {
  const label = clean(text).replace(/\s+/g, " ");
  if (measure(font, label) <= width) return label;
  let result = "";
  for (const { segment } of graphemes.segment(label)) {
    if (measure(font, result + segment + "…") > width) break;
    result += segment;
  }
  return result.trimEnd() + "…";
}

// Keep intentional line breaks. Split long words and scripts without spaces
// only between graphemes, including emoji sequences and combining marks.
export function wrapQuote(text: string, width: number, font: string, measure: Measure) {
  const lines: string[] = [];
  for (const paragraph of clean(text).split(/\r?\n/)) {
    let line = "";
    for (const word of paragraph.trim().split(/\s+/)) {
      const next = line ? line + " " + word : word;
      if (measure(font, next) <= width) {
        line = next;
        continue;
      }
      if (line) lines.push(line);
      line = "";
      for (const { segment } of graphemes.segment(word)) {
        if (line && measure(font, line + segment) > width) {
          lines.push(line);
          line = "";
        }
        line += segment;
      }
    }
    if (line) lines.push(line);
  }
  return lines;
}

interface Slide {
  quote: string[];
  note: string[];
}

function compose(format: Exclude<CardFormat, "auto">, quote: string, note: string, measure: Measure, template: Template, bold: boolean) {
  const w = format === "16:9" ? 1920 : 1080;
  const h = format === "9:16" ? 1920 : format === "4:5" ? 1350 : 1080;
  const framed = template === "Cinematic";
  const x = w > h ? 144 : framed ? 116 : 96;
  // Leave room for the controls drawn over the top and bottom of Stories.
  const top = format === "9:16" ? 260 : framed ? 112 : 82;
  const bottom = h - (format === "9:16" ? 310 : framed ? 112 : 86);
  const inset = template === "Bookish" ? (w > h ? 370 : 248) : 0;
  const width = w - 2 * x - inset;
  const bodyFont = (size: number) =>
    (template === "Signature" ? "italic " : "") + (bold ? "700 " : "400 ") + size + "px " + serif;
  const bodyTop = top + 128;
  const bodyBottom = bottom - 224;
  const space = bodyBottom - bodyTop;
  const notes = wrapQuote(note, width - 36, noteFont, measure);
  let size = w > h ? 88 : 80;
  let lines: string[];
  let leading: number;
  // Find the largest comfortable type that fits. At the minimum, paginate
  // instead of reducing the text to a caption or dropping the rest.
  for (;;) {
    leading = Math.round(size * 1.31);
    lines = wrapQuote(quote, width, bodyFont(size), measure);
    const height = 108 + lines.length * leading + (notes.length ? 36 + notes.length * 46 : 0);
    if (height <= space || size <= 44) break;
    size -= 4;
  }
  // Balance short passages without adding lines, especially on wide cards.
  if (lines.length >= 2 && lines.length <= 7 && !quote.includes("\n")) {
    const font = bodyFont(size);
    const widestWord = Math.max(...quote.split(/\s+/).map((word) => measure(font, word)));
    let low = Math.max(width * 0.65, widestWord);
    let high = width;
    for (let i = 0; i < 5 && low < high; i++) {
      const candidate = (low + high) / 2;
      const balanced = wrapQuote(quote, candidate, font, measure);
      if (balanced.length === lines.length) {
        lines = balanced;
        high = candidate;
      } else {
        low = candidate;
      }
    }
  }
  const slides: Slide[] = [];
  let q = 0;
  let n = 0;
  do {
    const take = Math.min(lines.length - q, Math.floor((space - 108) / leading));
    const room = space - (take ? 108 + take * leading + 36 : 0);
    const takeNotes = Math.max(0, Math.floor(room / 46));
    slides.push({
      quote: lines.slice(q, q + take),
      note: notes.slice(n, n + takeNotes),
    });
    q += take;
    n += takeNotes;
  } while (q < lines.length || n < notes.length);
  return { w, h, x, top, bottom, template, inset, width, bodyTop, bodyBottom, size, leading, slides };
}

export function layoutQuote(format: CardFormat, quote: string, note: string, measure: Measure, template: Template = "Editorial", bold = false) {
  if (format !== "auto") return compose(format, quote, note, measure, template, bold);
  for (const ratio of ["1:1", "4:5"] as const) {
    const layout = compose(ratio, quote, note, measure, template, bold);
    if (layout.slides.length === 1 && layout.size >= 60) return layout;
  }
  return compose("9:16", quote, note, measure, template, bold);
}

type Layout = ReturnType<typeof layoutQuote>;

// Only pass the selected, public footer into the renderer. The private
// library record, note contents and file names never enter the artwork.
export function recapFooter(recap: ReadingRecap, includeBook: boolean): QuoteCardData {
  const book = includeBook ? recap.featured : undefined;
  return {
    quote: "",
    recapHeading: recap.heading,
    bookTitle: book?.title ?? recap.period,
    bookAuthor: book ? [book.subtitle, recap.period].filter(Boolean).join(" · ") : "",
    coverUrl: book?.coverUrl,
  };
}

export function layoutRecap(format: CardFormat, recap: ReadingRecap, measure: Measure, template: Template) {
  const layout = layoutQuote(format === "auto" ? "4:5" : format, "", "", measure, template);
  layout.slides = recap.slides.map(s => ({
    quote: [s.label, s.value, ...s.details.map(([key,value]) => key + " " + value)],
    note: [],
  }));
  return layout;
}

interface Artwork {
  recapSlide?: RecapSlide;
  data: QuoteCardData;
  palette: Palette;
  colours?: Colours;
  phrase?: string;
  emphasis?: Emphasis;
  showProgress: boolean;
  cover: string | null;
  stamp: string;
  index: number;
}

// A single self-contained SVG is used for the preview, SVG export and PNG raster.
export function renderQuote(
  layout: Layout,
  { data, palette, showProgress, cover, stamp, index, colours, recapSlide, phrase = "", emphasis = "marker" }: Artwork,
  measure: Measure,
) {
  const { w, h, x, top, bottom, template, inset, bodyTop, bodyBottom, size, leading, slides } = layout;
  const width = w - x * 2;
  const bodyLeft = x + inset;
  const center = template === "Minimal" || template === "Classic";
  const signature = template === "Signature";
  const { paper, ink, muted, accent } = colours ?? palettes[palette];
  const slide = slides[index];
  const svg = [
    `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">`,
    `<rect width="${w}" height="${h}" fill="${paper}"/>`,
  ];
  if (template === "Cinematic" && cover) {
    svg.push(`<defs><filter id="haze"><feGaussianBlur stdDeviation="48"/></filter></defs>`,
      `<image href="${escapeXml(cover)}" x="-90" y="-90" width="${w+180}" height="${h+180}" preserveAspectRatio="xMidYMid slice" opacity=".24" filter="url(#haze)"/>`,
      `<rect x="${x - 64}" y="${top - 56}" width="${width + 128}" height="${bottom - top + 112}" fill="${paper}" fill-opacity=".92" rx="26"/>`);
  }
  if (template === "Classic") {
    for (const pad of [32,42]) svg.push(`<rect x="${pad}" y="${pad}" width="${w-2*pad}" height="${h-2*pad}" fill="none" stroke="${accent}" stroke-width="2" opacity=".58"/>`);
  }
  if (inset && cover) {
    const cw = inset - 48;
    const cy = (bodyTop + bodyBottom - cw * 1.5) / 2;
    svg.push(`<image x="${x}" y="${cy}" width="${cw}" height="${cw * 1.5}" preserveAspectRatio="xMidYMid slice" href="${escapeXml(cover)}"/>`,
      `<rect x="${x + 9}" y="${cy}" width="5" height="${cw*1.5}" fill="black" opacity=".16"/>`);
  }
  function text(value: string, left: number, baseline: number, font: string, color: string, end = false) {
    if (!value) return;
    const anchor = end ? "end" : "start";
    svg.push(`<text x="${left}" y="${baseline}" text-anchor="${anchor}" fill="${color}" style="font:${font}">${escapeXml(value)}</text>`);
  }

  // The stamp is a trusted bundled SVG. Book text is always escaped and
  // the optional cover has already been rasterized locally.
  const brandFont = `italic 600 42px ${wordmark}`;
  const brandX = center && !recapSlide ? (w - 94 - measure(brandFont, "Yomiri")) / 2 : x;
  svg.push(stamp.replace('<svg ', `<svg x="${brandX - 8}" y="${top - 8}" `)
    .replace('width="280" height="280"', 'width="88" height="88"'));
  text("Yomiri", brandX + 94, top + 50, brandFont, ink);
  if (recapSlide && data.recapHeading) {
    text(fitLabel(data.recapHeading, width - 290, labelFont, measure),
      w - x, top + 46, labelFont, muted, true);
  }

  if (recapSlide) {
    const { label, value, details, bars, milestone } = recapSlide;
    const width = layout.width;
    const mid = bodyLeft + width / 2;
    const height = bodyBottom - bodyTop;
    const cy = bodyTop + height * .46;
    const centered = center || milestone;
    const draw = (line: string, y: number, font: string, color: string) => {
      const fitted = fitLabel(line, width - 8, font, measure);
      text(fitted, centered ? mid - measure(font,fitted)/2 : bodyLeft, y, font, color);
    };
    const headline = (size: number) => `${signature ? "italic" : "400"} ${size}px ${serif}`;
    let size = Math.min(200, Math.floor(height * .29));
    while (size > 56 && measure(headline(size), value) > width - 8) size -= 4;
    if (milestone) {
      // A double-ring seal, inset from the caption and the detail row.
      const radius = Math.min(height * .32, width * .37);
      svg.push(`<g transform="translate(${mid} ${cy-16})" fill="none" stroke="${accent}" opacity=".34">`,
        `<circle r="${radius}" stroke-width="3"/><circle r="${radius-12}" stroke-width="6" stroke-dasharray="2 10"/>`,
        `<path d="M-11 ${-radius*.56}h22m-11 -11v22" stroke-width="4"/></g>`);
      while (size > 48 && measure(headline(size), value) > radius * 1.68) size -= 4;
      draw(value, cy + size*.25 - 16, headline(size), ink);
      draw(label, cy + radius*.54 - 16, `600 32px ${sans}`, accent);
    } else {
      draw(label, bodyTop + height*.15, `500 42px ${sans}`, accent);
      draw(value, bodyTop + height*.48, headline(size), ink);
      if (bars?.length) {
        const max = Math.max(1,...bars);
        const step = width / bars.length;
        const bar = Math.min(42,step*.68);
        bars.forEach((n,i) => {
          const h = 4 + n / max * height*.13;
          svg.push(`<rect x="${bodyLeft+(i+.5)*step-bar/2}" y="${bodyTop+height*.695-h}" width="${bar}" height="${h}" rx="${Math.min(4,bar/2)}" fill="${accent}" opacity="${n ? .88 : .25}"/>`);
        });
      }
    }
    details.forEach(([title,number],i) => {
      const cell = width / details.length;
      const start = bodyLeft + i*cell;
      const item = (v: string,y: number,font: string,color: string) => {
        const fitted = fitLabel(v, cell - 14, font, measure);
        text(fitted, centered ? start + (cell - measure(font,fitted))/2 : start,y,font,color);
      };
      item(number, bodyBottom - 62, `600 42px ${sans}`,ink);
      item(title, bodyBottom - 14,labelFont,muted);
    });
  } else {
    const gap = slide.note.length && slide.quote.length ? 36 : 0;
    const content = (slide.quote.length ? 108 + slide.quote.length * leading : 0)
      + gap + slide.note.length * 46;
    let y = Math.round((bodyTop + bodyBottom - content) / 2);
    if (slide.quote.length) {
      // Preserve dialogue punctuation. A second opening mark would appear
      // stacked directly above the author's own quotation marks.
      if (template === "Minimal" || /^["'“”‘’«»„‹›「『《]/u.test(slide.quote[0])) {
        const ruleX = center ? w / 2 - 40 : bodyLeft;
        svg.push(`<path d="M${ruleX} ${y + 64}h80" stroke="${accent}" stroke-width="5" stroke-linecap="round"/>`);
      } else {
        const mark = `700 148px ${serif}`;
        text("“", center ? (w - measure(mark, "“")) / 2 : bodyLeft - 6, y + 116, mark, accent);
      }
      y += 108;
      const compact = (v: string) => v.replace(/\s+/g,"");
      const needle = compact(phrase);
      const joined = slides.map(s => compact(s.quote.join(""))).join("");
      const start = needle ? joined.indexOf(needle) : -1;
      let offset = slides.slice(0,index).reduce((n,s) => n + compact(s.quote.join("")).length, 0);
      for (const line of slide.quote) {
        const font = signature ? `italic ${size}px ${serif}` : quoteFont(size);
        const end = start + needle.length;
        const left = center ? (w - measure(font, line))/2 : bodyLeft;
        let a = -1, b = 0;
        for (const { segment, index: pos } of graphemes.segment(line)) {
          if (!segment.trim()) continue;
          if (start >= 0 && offset >= start && offset < end) {
            if (a < 0) a = pos;
            b = pos + segment.length;
          }
          offset += segment.length;
        }
        if (a < 0) text(line, left, y + size, font, ink);
        else {
          const before = line.slice(0,a), hit = line.slice(a,b), after = line.slice(b);
          const attr = emphasis === "marker" ? "" : emphasis === "underline" ? 'text-decoration="underline"' :
            emphasis === "bold" ? 'font-weight="700"' : 'font-style="italic"';
          if (emphasis === "marker") svg.push(`<rect x="${left + measure(font,before)}" y="${y+size*.32}" width="${measure(font,hit)}" height="${size*.82}" rx="3" fill="${accent}" opacity=".24"/>`);
          svg.push(`<text x="${left}" y="${y+size}" fill="${ink}" style="font:${font}">${escapeXml(before)}${before.endsWith(" ") ? " " : ""}<tspan ${attr}>${escapeXml(hit)}</tspan>${after.startsWith(" ") ? " " : ""}${escapeXml(after)}</text>`);
        }
        y += leading;
      }
    }
    if (slide.note.length) {
      y += gap;
      svg.push(`<rect x="${bodyLeft}" y="${y}" width="4" height="${slide.note.length * 46}" fill="${accent}"/>`);
      for (const line of slide.note) {
        text(line, bodyLeft + 32, y + 34, noteFont, muted);
        y += 46;
      }
    }

  }
  if (signature) svg.push(`<path d="M${x} ${bottom-195} q60 -26 128 -4 t160 -12" fill="none" stroke="${accent}" stroke-width="4"/>`);
  else if (template !== "Minimal") {
    svg.push(`<path d="M${x} ${bottom - 174}h${width}" stroke="${muted}" stroke-opacity=".3" stroke-width="1.5"/>`);
  }
  const thumbnail = cover && !inset;
  if (thumbnail) {
    const y = bottom - 132;
    svg.push(`<clipPath id="cover"><rect x="${x}" y="${y}" width="88" height="132" rx="6"/></clipPath>`,
      `<image href="${escapeXml(cover)}" x="${x}" y="${y}" width="88" height="132" preserveAspectRatio="xMidYMid slice" clip-path="url(#cover)"/>`,
      `<rect x="${x + 6}" y="${y}" width="3" height="132" fill="black" opacity=".13"/>`);
  }

  // Reserve one narrow column for optional progress and carousel numbering.
  const labelX = thumbnail ? x + 116 : x;
  const counter = slides.length > 1 ? `${index + 1} / ${slides.length}` : "";
  const progress = showProgress && Number.isFinite(data.percentage)
    ? `${data.percentage!.toFixed(1)}%` : "";
  const aside = Math.max(measure(labelFont, counter), measure(labelFont, progress));
  const available = w - labelX - x - (aside ? aside + 32 : 0);
  // Bound wrapping work even when imported metadata contains a very long title.
  const title = fitLabel(data.bookTitle, available * 2, titleFont, measure);
  const titleLines = measure(titleFont, title) > available
    ? wrapQuote(title, available, titleFont, measure)
    : [title];
  const author = fitLabel(data.bookAuthor, available, authorFont, measure);
  const mid = bottom - 66;
  const second = titleLines.length > 1;
  const firstY = mid + 13 - (second ? 21 : 0) - (author ? 24 : 0);
  text(titleLines[0], labelX, firstY, titleFont, ink);
  if (second) {
    const last = titleLines[1] + (titleLines.length > 2 ? "…" : "");
    text(fitLabel(last, available, titleFont, measure), labelX, firstY + 42, titleFont, ink);
  }
  text(author, labelX, firstY + (second ? 88 : 46), authorFont, muted);
  text(counter, w - x, mid + (progress ? -12 : 10), labelFont, muted, true);
  text(progress, w - x, mid + (counter ? 32 : 10), labelFont, muted, true);
  svg.push("</svg>");
  return svg.join("\n");
}
