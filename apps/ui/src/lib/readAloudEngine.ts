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
}

const SKIP_TAGS = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "RT", "RP"]);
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
    if (SKIP_TAGS.has(cur.tagName)) return true;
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
    if (jp > 4) return "ja";
    if (kr > 4) return "ko";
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
      const spaceIdx = text.lastIndexOf(" ", cut);
      if (spaceIdx > segStart + Math.floor(maxLen * 0.5)) {
        cut = spaceIdx + 1;
      }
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
  const isCjk = lang.startsWith("zh") || lang.startsWith("ja") || lang.startsWith("ko");
  const maxLen = isCjk ? 60 : 180;
  const rawSentences: { start: number; end: number; text: string }[] = [];

  if (typeof Intl !== "undefined" && "Segmenter" in Intl) {
    const seg = new Intl.Segmenter(lang, { granularity: "sentence" });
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
  const blockMap = new Map<Element, TextRun[]>();
  const blockOrder: Element[] = [];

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
      let runs = blockMap.get(block);
      if (!runs) {
        runs = [];
        blockMap.set(block, runs);
        blockOrder.push(block);
      }
      const prevEnd = runs.length > 0 ? runs[runs.length - 1].end : 0;
      runs.push({ node: txt, start: prevEnd, end: prevEnd + txt.data.length });
    }
    node = walker.nextNode();
  }

  const sampleText = proseRoot.textContent?.slice(0, 600) ?? "";
  const effectiveLang = detectDominantLang(sampleText, bookLang || "id");

  const segments: ReadAloudSegment[] = [];
  for (const block of blockOrder) {
    const runs = blockMap.get(block);
    if (!runs || runs.length === 0) continue;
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
  const effectiveLang = detectDominantLang(plainText.slice(0, 600), bookLang || "id");
  const segments: ReadAloudSegment[] = [];
  for (const para of plainText.split(/\n{2,}/)) {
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
): number {
  if (segments.length === 0) return 0;

  if (startFromText && startFromText.trim().length > 0) {
    const needle = startFromText.trim().toLowerCase().slice(0, 80);
    const exactIdx = segments.findIndex((s) =>
      s.spokenText.toLowerCase().includes(needle),
    );
    if (exactIdx >= 0) return exactIdx;
    const firstWords = needle.split(/\s+/).slice(0, 4).join(" ");
    if (firstWords.length >= 3) {
      const partialIdx = segments.findIndex((s) =>
        s.spokenText.toLowerCase().includes(firstWords),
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
