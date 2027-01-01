/**
 * Zero-DOM-Mutation Read Aloud Sentence Segmenter & CSS Custom Highlight Manager.
 *
 * Guarantees:
 * - Never calls `splitText()` or wraps text in `<span>` -> UTF-16 highlight offsets,
 *   EPUB CFI, `TextQuoteSelector`, user notes, and search hits stay 100% invariant.
 * - Uses dedicated `CSS.highlights.set("hr-read-aloud", ...)` isolated from `hr-hl-*`
 *   and `hr-search-*`.
 * - Segments sentences using `Intl.Segmenter` and sub-splits long sentences to
 *   <= 180 chars (Latin/ID) or <= 60 chars (CJK) so Windows WebView2 speech never hits
 *   the 15-second silent Chromium stall bug.
 */

export interface ReadAloudSegment {
  index: number;
  rawText: string;
  spokenText: string;
  range: Range | null;
  sourceRange?: (start: number, end: number) => Range | null;
  boundary?: "heading" | "paragraph" | "sentence" | "clause";
}

const SKIP_TAGS = new Set([
  "SCRIPT",
  "STYLE",
  "NOSCRIPT",
  "RT",
  "RP",
  "HEADER",
  "FOOTER",
]);
const BLOCK_TAGS = new Set([
  "P",
  "H1",
  "H2",
  "H3",
  "H4",
  "H5",
  "H6",
  "LI",
  "BLOCKQUOTE",
  "PRE",
  "DT",
  "DD",
  "FIGCAPTION",
  "TD",
  "TH",
]);

interface TextRun {
  node: Text;
  start: number;
  end: number;
}

function isSkippedElement(el: Element | null): boolean {
  let cur: Element | null = el;
  while (cur) {
    if (
      SKIP_TAGS.has(cur.tagName) ||
      cur.matches(
        '[role="doc-pagebreak"],[role="doc-footnote"],[aria-hidden="true"]',
      )
    )
      return true;
    if (cur.tagName === "ASIDE") {
      const epubType = cur.getAttribute("epub:type") ?? "";
      const role = cur.getAttribute("role") ?? "";
      if (
        epubType.includes("footnote") ||
        epubType.includes("endnote") ||
        epubType.includes("rearnote") ||
        role === "doc-footnote"
      ) {
        return true;
      }
    }
    cur = cur.parentElement;
  }
  return false;
}

export function detectDominantLang(sample: string, fallback = "id"): string {
  const clean = sample.replace(/\s+/g, "");
  if (!clean) return fallback;
  let cjk = 0;
  let jp = 0;
  let kr = 0;
  for (const ch of clean) {
    const code = ch.codePointAt(0) ?? 0;
    if (code >= 0x3040 && code <= 0x30ff) {
      jp++;
      cjk++;
    } else if (code >= 0xac00 && code <= 0xd7af) {
      kr++;
      cjk++;
    } else if (code >= 0x4e00 && code <= 0x9fff) {
      cjk++;
    }
  }
  if (cjk / clean.length > 0.28) {
    if (jp > 0) return "ja";
    if (kr > 0) return "ko";
    return "zh";
  }
  return fallback;
}

function splitLongClause(
  text: string,
  baseStart: number,
  maxLen: number,
): { start: number; end: number; text: string }[] {
  if (text.length <= maxLen) {
    return [{ start: baseStart, end: baseStart + text.length, text }];
  }
  const chunks: { start: number; end: number; text: string }[] = [];
  const regex = /[,;:—–、，；：…]+/g;
  const breakPoints: number[] = [];
  let m: RegExpExecArray | null = regex.exec(text);
  while (m) {
    breakPoints.push(m.index + m[0].length);
    m = regex.exec(text);
  }
  breakPoints.push(text.length);

  let segStart = 0;
  let lastValidEnd = 0;
  for (const bp of breakPoints) {
    if (bp - segStart > maxLen && lastValidEnd > segStart) {
      chunks.push({
        start: baseStart + segStart,
        end: baseStart + lastValidEnd,
        text: text.slice(segStart, lastValidEnd),
      });
      segStart = lastValidEnd;
    }
    // Hard word-boundary split if a single clause still exceeds maxLen
    while (bp - segStart > maxLen) {
      let cut = segStart + maxLen;
      const spaceIdx = text.lastIndexOf(" ", cut - 1);
      if (spaceIdx > segStart + Math.floor(maxLen * 0.5)) {
        cut = spaceIdx + 1;
      }
      if (/[\ud800-\udbff]/u.test(text[cut - 1])) cut--;
      chunks.push({
        start: baseStart + segStart,
        end: baseStart + cut,
        text: text.slice(segStart, cut),
      });
      segStart = cut;
    }
    lastValidEnd = bp;
  }
  if (segStart < text.length) {
    chunks.push({
      start: baseStart + segStart,
      end: baseStart + text.length,
      text: text.slice(segStart),
    });
  }
  return chunks;
}

function segmentBlockText(
  blockText: string,
  lang: string,
): { start: number; end: number; text: string }[] {
  const isCjk =
    lang.startsWith("zh") || lang.startsWith("ja") || lang.startsWith("ko");
  const maxLen = isCjk ? 60 : 180;
  const rawSentences: { start: number; end: number; text: string }[] = [];

  if (typeof Intl !== "undefined" && "Segmenter" in Intl) {
    let seg: Intl.Segmenter;
    try {
      seg = new Intl.Segmenter(lang, { granularity: "sentence" });
    } catch {
      seg = new Intl.Segmenter("id", { granularity: "sentence" });
    }
    for (const part of seg.segment(blockText)) {
      rawSentences.push({
        start: part.index,
        end: part.index + part.segment.length,
        text: part.segment,
      });
    }
  } else {
    const regex = /[^.!?。！？\n]+[.!?。！？\n]*/g;
    let m: RegExpExecArray | null = regex.exec(blockText);
    while (m) {
      rawSentences.push({
        start: m.index,
        end: m.index + m[0].length,
        text: m[0],
      });
      m = regex.exec(blockText);
    }
  }

  const out: { start: number; end: number; text: string }[] = [];
  for (const s of rawSentences) {
    for (const piece of splitLongClause(s.text, s.start, maxLen)) {
      if (/[\p{L}\p{N}]/u.test(piece.text)) {
        out.push(piece);
      }
    }
  }
  return out;
}

function buildRangeFromRuns(
  runs: TextRun[],
  startOff: number,
  endOff: number,
): Range | null {
  if (runs.length === 0 || endOff <= startOff) return null;
  let startNode: Text | null = null;
  let startLocal = 0;
  let endNode: Text | null = null;
  let endLocal = 0;

  for (const r of runs) {
    if (!startNode && startOff >= r.start && startOff < r.end) {
      startNode = r.node;
      startLocal = startOff - r.start;
    }
    if (endOff > r.start && endOff <= r.end) {
      endNode = r.node;
      endLocal = endOff - r.start;
      break;
    }
  }

  if (!startNode || !endNode) return null;
  try {
    const range = document.createRange();
    range.setStart(startNode, Math.min(startLocal, startNode.length));
    range.setEnd(endNode, Math.min(endLocal, endNode.length));
    return range;
  } catch {
    return null;
  }
}

function cleanSpokenText(raw: string): string {
  return raw
    .replace(/\s+/g, " ")
    .replace(/\u00a0/g, " ")
    .trim();
}

/**
 * Extracts an ordered array of zero-DOM-mutation `ReadAloudSegment`s from `#yomiri-prose-root`.
 */
export function extractProseReadAloudSegments(
  proseRoot: HTMLElement,
  bookLang = "id",
): ReadAloudSegment[] {
  // Group contiguous text nodes belonging to the same block ancestor
  const blocks: { block: Element; runs: TextRun[] }[] = [];

  const walker = document.createTreeWalker(proseRoot, NodeFilter.SHOW_TEXT);
  let node = walker.nextNode();
  while (node) {
    const txt = node as Text;
    const parent = txt.parentElement;
    if (parent && !isSkippedElement(parent) && txt.data.length > 0) {
      let block: Element = proseRoot;
      let cur: Element | null = parent;
      while (cur && cur !== proseRoot) {
        if (BLOCK_TAGS.has(cur.tagName)) {
          block = cur;
          break;
        }
        cur = cur.parentElement;
      }
      // A nested list interrupts its parent. Keep later siblings in DOM order.
      let group = blocks.at(-1);
      if (!group || group.block !== block) {
        group = { block, runs: [] };
        blocks.push(group);
      }
      const runs = group.runs;
      const prevEnd = runs.length > 0 ? runs[runs.length - 1].end : 0;
      runs.push({ node: txt, start: prevEnd, end: prevEnd + txt.data.length });
    }
    node = walker.nextNode();
  }

  const sampleText = proseRoot.textContent?.slice(0, 600) ?? "";
  const effectiveLang = detectDominantLang(sampleText, bookLang || "id");

  const segments: ReadAloudSegment[] = [];
  for (const { block, runs } of blocks) {
    const fullText = runs.map((r) => r.node.data).join("");
    if (!/[\p{L}\p{N}]/u.test(fullText)) continue;

    for (const piece of segmentBlockText(fullText, effectiveLang)) {
      const spoken = cleanSpokenText(piece.text);
      if (!spoken) continue;
      // Trim leading/trailing whitespace from highlight range bounds
      const leadTrim = piece.text.length - piece.text.trimStart().length;
      const trailTrim = piece.text.length - piece.text.trimEnd().length;
      const rStart = piece.start + leadTrim;
      const rEnd = Math.max(rStart + 1, piece.end - trailTrim);
      const range = buildRangeFromRuns(runs, rStart, rEnd);
      segments.push({
        index: segments.length,
        rawText: piece.text,
        spokenText: spoken,
        range,
        sourceRange: (start, end) =>
          buildRangeFromRuns(runs, rStart + start, rStart + end),
        boundary:
          piece.end >= fullText.trimEnd().length
            ? /^H[1-6]$/.test(block.tagName)
              ? "heading"
              : "paragraph"
            : "sentence",
      });
    }
  }

  return segments;
}

/**
 * Extracts plain-text segments (without DOM Range) for Fixed PDF / OCR text fallback.
 */
export function extractPlainTextReadAloudSegments(
  plainText: string,
  bookLang = "id",
): ReadAloudSegment[] {
  const effectiveLang = detectDominantLang(
    plainText.slice(0, 600),
    bookLang || "id",
  );
  const segments: ReadAloudSegment[] = [];
  for (const para of plainText.split(/\n+/)) {
    const cleanPara = para.replace(/\s+/g, " ").trim();
    if (!cleanPara) continue;
    for (const piece of segmentBlockText(cleanPara, effectiveLang)) {
      const spoken = cleanSpokenText(piece.text);
      if (!spoken) continue;
      segments.push({
        index: segments.length,
        rawText: piece.text,
        spokenText: spoken,
        range: null,
        boundary: piece.end >= cleanPara.length ? "paragraph" : "sentence",
      });
    }
  }
  return segments;
}

/**
 * Finds the first segment currently visible inside `viewportEl` (or matching a selected phrase).
 */
export function findInitialSegmentIndex(
  segments: ReadAloudSegment[],
  viewportEl: HTMLElement | null,
  startFromText?: string | null,
  selection?: Range | null,
): number {
  if (segments.length === 0) return 0;

  if (selection) {
    const match = segments.findIndex(
      ({ range }) =>
        range &&
        range.startContainer.isConnected &&
        range.compareBoundaryPoints(Range.START_TO_END, selection) > 0 &&
        range.compareBoundaryPoints(Range.END_TO_START, selection) < 0,
    );
    if (match >= 0) return match;
  }
  if (startFromText && startFromText.trim().length > 0) {
    const needle = cleanSpokenText(startFromText).toLowerCase().slice(0, 80);
    const exactIdx = segments.findIndex((s) =>
      cleanSpokenText(s.rawText).toLowerCase().includes(needle),
    );
    if (exactIdx >= 0) return exactIdx;
    const firstWords = needle.split(/\s+/).slice(0, 4).join(" ");
    if (firstWords.length >= 3) {
      const partialIdx = segments.findIndex((s) =>
        cleanSpokenText(s.rawText).toLowerCase().includes(firstWords),
      );
      if (partialIdx >= 0) return partialIdx;
    }
  }

  if (!viewportEl) return 0;
  const vp = viewportEl.getBoundingClientRect();
  for (let i = 0; i < segments.length; i++) {
    const r = segments[i].range;
    if (!r) continue;
    const rect = r.getBoundingClientRect();
    if (
      rect.width > 0 &&
      rect.height > 0 &&
      rect.right > vp.left + 8 &&
      rect.left < vp.right - 8 &&
      rect.bottom > vp.top + 8 &&
      rect.top < vp.bottom - 8
    ) {
      return i;
    }
  }
  return 0;
}

/** Applies zero-DOM-mutation CSS Custom Highlight (`hr-read-aloud`) to the active spoken sentence. */
export function setReadAloudHighlight(range: Range | null): void {
  if (typeof CSS === "undefined" || !("highlights" in CSS)) return;
  const registry = (CSS as unknown as { highlights: Map<string, Highlight> })
    .highlights;
  if (!range) {
    registry.delete("hr-read-aloud");
    return;
  }
  try {
    const hl = new Highlight(range);
    registry.set("hr-read-aloud", hl);
  } catch {
    registry.delete("hr-read-aloud");
  }
}

export function clearReadAloudHighlight(): void {
  setReadAloudHighlight(null);
}

export type SpeechOptions = NonNullable<
  import("./readerProfiles").ReaderOptions["audio"]
>;
export function planSpeech(
  source: ReadAloudSegment[],
  options: SpeechOptions = {},
) {
  const out: ReadAloudSegment[] = [];
  const rows =
    typeof options.pronunciation === "string"
      ? options.pronunciation.slice(0, 8000).split("\n").slice(0, 40)
      : [];
  const rules = new Map<string, string>();
  for (const row of rows) {
    const sep = row.indexOf("=");
    if (sep < 1) continue;
    const term = row.slice(0, sep).trim().toLowerCase(),
      value = row.slice(sep + 1).trim();
    if (term && value && term.length <= 64 && value.length <= 100)
      rules.set(term, value);
  }
  const alternatives = [...rules.keys()]
    .sort((a, b) => b.length - a.length)
    .map((term) => term.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  const pattern = rules.size
    ? new RegExp(
        "(?<![\\p{L}\\p{M}\\p{N}])(?:" +
          alternatives.join("|") +
          ")(?![\\p{L}\\p{M}\\p{N}])",
        "giu",
      )
    : null;
  for (const item of source) {
    const text = item.spokenText;
    if (
      options.skip !== false &&
      /^(?:(?:halaman|hal\.?|page)\s*)?\d{1,5}(?:\s*\/\s*\d+)?$/iu.test(text)
    )
      continue;
    const raw = item.rawText.trim();
    const pieces =
      options.pauses === false ? [raw] : raw.split(/(?<=[,;:，；])\s+(?!\d)/u);
    let cursor = 0;
    for (const [i, piece] of pieces.entries()) {
      const start = raw.indexOf(piece, cursor);
      cursor = start + piece.length;
      let spoken = cleanSpokenText(piece);
      if (options.skip !== false)
        spoken = spoken.replace(/(?:https?:\/\/|www\.)\S{24,}/giu, "").trim();
      if (!/[\p{L}\p{N}]/u.test(spoken)) continue;
      if (pattern) {
        const changed = spoken.replace(
          pattern,
          (word) => rules.get(word.toLowerCase()) ?? word,
        );
        if (changed.length <= 600) spoken = changed;
      }
      out.push({
        ...item,
        index: out.length,
        rawText: piece,
        spokenText: spoken,
        range:
          pieces.length > 1
            ? (item.sourceRange?.(start, cursor) ?? item.range)
            : item.range,
        boundary: i === pieces.length - 1 ? item.boundary : "clause",
      });
    }
  }
  return out;
}
export function pauseAfter(segment: ReadAloudSegment, enabled = true) {
  if (!enabled) return 0;
  return { heading: 850, paragraph: 510, sentence: 240, clause: 115 }[
    segment.boundary ?? "sentence"
  ];
}
export function duration(
  segment: ReadAloudSegment,
  rate: number,
  pauses = true,
) {
  const words =
    segment.spokenText.match(
      /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]|[^\s\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]+/gu,
    )?.length ?? 1;
  return (
    (words * 60) / (165 * speechRate(rate)) + pauseAfter(segment, pauses) / 1000
  );
}
export function skipSpeech(
  items: ReadAloudSegment[],
  start: number,
  seconds: number,
  rate: number,
  pauses = true,
) {
  if (!items.length) return -1;
  let i = Math.min(items.length - 1, Math.max(0, Math.trunc(start) || 0)),
    remaining = Math.abs(seconds);
  while (remaining > 0 && i >= 0 && i < items.length) {
    if (seconds < 0) i--;
    if (i < 0) break;
    remaining -= duration(items[i], rate, pauses);
    if (seconds >= 0) i++;
  }
  return Math.min(items.length - 1, Math.max(0, i));
}
export function resumeSpeech(
  items: ReadAloudSegment[],
  chapter: number,
  saved?: import("./tauri").ListeningPosition | null,
) {
  if (saved?.chapter !== chapter || !saved.excerpt) return -1;
  const matches = (s: ReadAloudSegment) =>
    speechExcerpt(s.rawText) === saved.excerpt;
  if (items[saved.index] && matches(items[saved.index])) return saved.index;
  const i = items.findIndex(matches);
  return i >= 0 && !items.slice(i + 1).some(matches) ? i : -1;
}

export function speechRate(rate: unknown) {
  return typeof rate === "number" && Number.isFinite(rate)
    ? Math.max(0.5, Math.min(2.5, rate))
    : 1;
}
export function speechExcerpt(text: string) {
  return text
    .trim()
    .slice(0, 120)
    .replace(/[\ud800-\udbff]$/u, "");
}

// Split oversized queues at Android's IPC limits. Progress stays chapter-relative.
export function speechBatch(items: ReadAloudSegment[], start: number) {
  const encoder = new TextEncoder();
  let bytes = 0,
    offset = 0;
  for (let i = 0; i < items.length; i++) {
    const size = encoder.encode(items[i].spokenText).byteLength;
    if (bytes + size > 2_000_000 || i - offset >= 12000) {
      if (start < i) return { offset, end: i };
      offset = i;
      bytes = 0;
    }
    bytes += size;
  }
  return { offset, end: items.length };
}
