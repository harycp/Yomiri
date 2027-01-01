/**
 * Zero-DOM-Mutation CSS Custom Highlight Engine + Triple-Selector Anti-Drift Anchoring.
 *
 * - Never calls `textNode.splitText()` or inserts `<span>` wrappers for user highlights.
 * - Anchors every reflowable highlight with `TextAnchor`:
 *     1. Canonical UTF-16 character offsets relative to `#yomiri-prose-root`
 *     2. EPUB CFI 1.1 range identifier
 *     3. W3C `TextQuoteSelector` (`exact`, `prefix`, `suffix`) for automatic self-healing
 * - Renders styles (`background`, `underline`, `strikethrough`, `wavy`) via `CSS.highlights`
 *   with dynamically generated `::highlight(hr-hl-<key>)` rules.
 * - Provides deterministic pointer hit-testing (innermost/shortest highlight wins) and
 *   out-of-flow note-badge coordinates so note icons never pollute the book DOM.
 */

import type { HighlightStyle, Note, TextAnchor } from "./tauri";

export interface ResolvedHighlightEntry {
  note: Note;
  range: Range;
  charLength: number;
  anchor: TextAnchor | null;
  healed: boolean;
}

export interface NoteBadgePin {
  note: Note;
  left: number;
  top: number;
  hasNoteBody: boolean;
}

const HIGHLIGHT_STYLE_SHEET_ID = "yomiri-dynamic-highlights-css";
const REGISTERED_KEYS_PREFIX = "hr-hl-";

/**
 * Curated highlight color palettes across all 4 visual styles.
 */
export const HIGHLIGHT_PALETTES: Record<HighlightStyle, string[]> = {
  background: ["#FEF3CD", "#CEFACD", "#CDE9FA", "#F3C9C9", "#E9D5FF", "#FED7AA"],
  underline: ["#EF4444", "#3B82F6", "#F59E0B", "#10B981", "#A855F7", "#EC4899"],
  strikethrough: ["#EF4444", "#3B82F6", "#F59E0B", "#10B981", "#64748B", "#EC4899"],
  wavy: ["#EF4444", "#3B82F6", "#F59E0B", "#10B981", "#A855F7", "#EC4899"],
};

function isExcludedNode(node: Node, root: HTMLElement): boolean {
  let cur: Node | null = node.parentNode;
  while (cur && cur !== root) {
    if (cur.nodeType === Node.ELEMENT_NODE) {
      const el = cur as Element;
      const tag = el.tagName.toLowerCase();
      if (tag === "script" || tag === "style" || tag === "noscript") {
        return true;
      }
      const epubType = (
        el.getAttribute("epub:type") ??
        el.getAttribute("role") ??
        ""
      ).toLowerCase();
      if (
        tag === "aside" &&
        (epubType.includes("footnote") ||
          epubType.includes("endnote") ||
          epubType.includes("rearnote") ||
          epubType.includes("doc-footnote"))
      ) {
        return true;
      }
    }
    cur = cur.parentNode;
  }
  return false;
}

interface TextRun {
  node: Text;
  start: number;
  end: number;
}

function collectCanonicalTextRuns(root: HTMLElement): {
  runs: TextRun[];
  fullText: string;
} {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const runs: TextRun[] = [];
  const chunks: string[] = [];
  let offset = 0;

  let cur = walker.nextNode();
  while (cur) {
    if (!isExcludedNode(cur, root)) {
      const val = cur.nodeValue ?? "";
      if (val.length > 0) {
        runs.push({ node: cur as Text, start: offset, end: offset + val.length });
        chunks.push(val);
        offset += val.length;
      }
    }
    cur = walker.nextNode();
  }
  return { runs, fullText: chunks.join("") };
}

function buildRangeFromOffsets(
  runs: TextRun[],
  startOffset: number,
  endOffset: number,
): Range | null {
  if (runs.length === 0 || endOffset <= startOffset) return null;

  let startNode: Text | null = null;
  let startLocal = 0;
  let endNode: Text | null = null;
  let endLocal = 0;

  // Binary search for start run
  let lo = 0;
  let hi = runs.length - 1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (runs[mid].end <= startOffset) {
      lo = mid + 1;
    } else if (runs[mid].start > startOffset) {
      hi = mid - 1;
    } else {
      startNode = runs[mid].node;
      startLocal = startOffset - runs[mid].start;
      break;
    }
  }

  // Binary search for end run (inclusive of run.end)
  lo = 0;
  hi = runs.length - 1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (runs[mid].end < endOffset) {
      lo = mid + 1;
    } else if (runs[mid].start >= endOffset) {
      hi = mid - 1;
    } else {
      endNode = runs[mid].node;
      endLocal = endOffset - runs[mid].start;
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

/**
 * Computes a compact structural EPUB CFI 1.1 point path inside `root` for a `(node, offset)` pair.
 */
function buildInnerCfiSteps(node: Node, offset: number, root: HTMLElement): string {
  const parts: string[] = [];
  let cur: Node | null = node;

  if (cur.nodeType === Node.TEXT_NODE && cur.parentNode) {
    // Count odd text chunk index among siblings
    const parent = cur.parentNode;
    let elementCount = 0;
    let textOffsetInChunk = offset;
    for (const sibling of Array.from(parent.childNodes)) {
      if (sibling === cur) break;
      if (sibling.nodeType === Node.ELEMENT_NODE) {
        elementCount += 1;
        textOffsetInChunk = offset;
      } else if (sibling.nodeType === Node.TEXT_NODE) {
        textOffsetInChunk += (sibling.nodeValue ?? "").length;
      }
    }
    const oddStep = elementCount * 2 + 1;
    parts.unshift(`/${oddStep}:${textOffsetInChunk}`);
    cur = parent;
  }

  while (cur && cur !== root) {
    const parent: Node | null = cur.parentNode;
    if (!parent) break;
    if (cur.nodeType === Node.ELEMENT_NODE) {
      let elemIdx = 0;
      for (const sibling of Array.from((parent as Element).children ?? [])) {
        elemIdx += 1;
        if (sibling === cur) break;
      }
      const idAttr = (cur as Element).getAttribute("id");
      const idPart = idAttr ? `[${idAttr.replace(/[\[\]^,;=()]/g, "")}]` : "";
      parts.unshift(`/${elemIdx * 2}${idPart}`);
    }
    cur = parent;
  }

  return parts.join("");
}

/**
 * Captures a complete Triple-Selector `TextAnchor` from the active DOM `Range` inside `proseRoot`.
 */
export function captureTextAnchor(
  range: Range,
  proseRoot: HTMLElement,
  spineIndex: number,
): TextAnchor | null {
  if (!proseRoot.contains(range.commonAncestorContainer)) return null;
  const { runs, fullText } = collectCanonicalTextRuns(proseRoot);
  if (runs.length === 0) return null;

  let startOffset = -1;
  let endOffset = -1;

  for (const run of runs) {
    if (startOffset === -1) {
      if (run.node === range.startContainer) {
        startOffset = run.start + range.startOffset;
      } else if (range.intersectsNode(run.node)) {
        startOffset = run.start;
      }
    }
    if (run.node === range.endContainer) {
      endOffset = run.start + range.endOffset;
    } else if (range.intersectsNode(run.node)) {
      endOffset = run.end;
    }
  }

  if (startOffset < 0 || endOffset <= startOffset) {
    const rawExact = range.toString();
    if (!rawExact.trim()) return null;
    const found = fullText.indexOf(rawExact);
    if (found < 0) return null;
    startOffset = found;
    endOffset = found + rawExact.length;
  }

  const exact = fullText.slice(startOffset, endOffset);
  if (!exact.trim()) return null;

  // Do not cut a surrogate pair at the edge of the saved context. Rust
  // expects valid Unicode even though the selector uses UTF-16 positions.
  const prefix = fullText.slice(Math.max(0, startOffset - 32), startOffset)
    .replace(/^[\udc00-\udfff]/u, "");
  const suffix = fullText.slice(endOffset, endOffset + 32)
    .replace(/[\ud800-\udbff]$/u, "");

  const spineStep = (spineIndex + 1) * 2;
  const startCfi = buildInnerCfiSteps(range.startContainer, range.startOffset, proseRoot);
  const endCfi = buildInnerCfiSteps(range.endContainer, range.endOffset, proseRoot);
  const cfiRange = `epubcfi(/6/${spineStep}!/4,${startCfi || "/1:0"},${endCfi || "/1:0"})`;

  return {
    spine_index: spineIndex,
    cfi_range: cfiRange,
    text_position: { start: startOffset, end: endOffset },
    text_quote: { exact, prefix, suffix },
  };
}

/**
 * Self-healing resolution of a `TextAnchor` against the current prose DOM.
 */
function resolveAnchorWithSelfHealing(
  anchor: TextAnchor,
  runs: TextRun[],
  fullText: string,
  requireUniqueContext = false,
): { range: Range; healed: boolean; nextAnchor: TextAnchor } | null {
  const { start, end } = anchor.text_position;
  const { exact, prefix, suffix } = anchor.text_quote;

  // 1. Primary fast path: exact match at stored UTF-16 offset
  if (
    start >= 0 &&
    end > start &&
    end <= fullText.length &&
    (!exact || fullText.slice(start, end) === exact)
  ) {
    const range = buildRangeFromOffsets(runs, start, end);
    if (range) return { range, healed: false, nextAnchor: anchor };
  }

  if (!exact) return null;

  // 2. Self-healing path A: match `prefix + exact + suffix` around expected offset
  const candidates: number[] = [];
  let pos = 0;
  while (pos <= fullText.length - exact.length) {
    const idx = fullText.indexOf(exact, pos);
    if (idx < 0) break;
    candidates.push(idx);
    pos = idx + 1;
  }

  if (candidates.length > 0) {
    let bestIdx = candidates[0];
    let bestScore = -Infinity;
    let ties=0;

    for (const idx of candidates) {
      let score = 0;
      const actualPre = fullText.slice(Math.max(0, idx - prefix.length), idx);
      const actualSuf = fullText.slice(idx + exact.length, idx + exact.length + suffix.length);
      if (prefix && actualPre === prefix) score += 100;
      else if (prefix && actualPre.endsWith(prefix.slice(-12))) score += 45;
      if (suffix && actualSuf === suffix) score += 100;
      else if (suffix && actualSuf.startsWith(suffix.slice(0, 12))) score += 45;

      // Prefer candidate closest to original offset
      const distPenalty = Math.min(40, Math.abs(idx - start) / 250);
      if(!requireUniqueContext)score -= distPenalty;

      if(score===bestScore)ties++;
      if (score > bestScore) {
        ties=1;
        bestScore = score;
        bestIdx = idx;
      }
    }

    if(requireUniqueContext&&ties>1)return null;
    const range = buildRangeFromOffsets(runs, bestIdx, bestIdx + exact.length);
    if (range) {
      return {
        range,
        healed: bestIdx !== start,
        nextAnchor: {
          ...anchor,
          text_position: { start: bestIdx, end: bestIdx + exact.length },
        },
      };
    }
  }

  // An example must not silently point at a different sentence with the same opening.
  if(requireUniqueContext)return null;

  // 3. Self-healing path B: whitespace-collapsed fuzzy substring fallback
  const compactNeedle = exact.replace(/\s+/g, " ").trim();
  if (compactNeedle.length >= 4) {
    const firstWord = compactNeedle.split(" ").slice(0, 4).join(" ");
    const idx = fullText.indexOf(firstWord);
    if (idx >= 0) {
      const endApprox = Math.min(fullText.length, idx + exact.length);
      const range = buildRangeFromOffsets(runs, idx, endApprox);
      if (range) {
        return {
          range,
          healed: true,
          nextAnchor: {
            ...anchor,
            text_position: { start: idx, end: endApprox },
          },
        };
      }
    }
  }

  return null;
}

function hexToRgba(hex: string, alpha: number): string {
  const clean = hex.replace("#", "").trim();
  const full =
    clean.length === 3
      ? clean
          .split("")
          .map((c) => c + c)
          .join("")
      : clean;
  if (full.length !== 6) return `rgba(254, 243, 205, ${alpha})`;
  const r = Number.parseInt(full.slice(0, 2), 16);
  const g = Number.parseInt(full.slice(2, 4), 16);
  const b = Number.parseInt(full.slice(4, 6), 16);
  if ([r, g, b].some((v) => Number.isNaN(v))) {
    return `rgba(254, 243, 205, ${alpha})`;
  }
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

function buildHighlightCssKey(style: HighlightStyle, colorHex: string): string {
  const safeHex = colorHex.replace(/[^a-fA-F0-9]/g, "").toLowerCase() || "fef3cd";
  return `${REGISTERED_KEYS_PREFIX}${style}-${safeHex}`;
}

function ensureDynamicHighlightStyles(
  entries: Map<string, { style: HighlightStyle; colorHex: string }>,
): void {
  let styleEl = document.getElementById(
    HIGHLIGHT_STYLE_SHEET_ID,
  ) as HTMLStyleElement | null;
  if (!styleEl) {
    styleEl = document.createElement("style");
    styleEl.id = HIGHLIGHT_STYLE_SHEET_ID;
    document.head.appendChild(styleEl);
  }

  const rules: string[] = [];
  for (const [key, { style, colorHex }] of entries) {
    switch (style) {
      case "background":
        rules.push(
          `::highlight(${key}) { background-color: ${hexToRgba(colorHex, 0.42)}; color: inherit; }`,
        );
        break;
      case "underline":
        rules.push(
          `::highlight(${key}) { text-decoration: underline 2px solid ${colorHex}; text-underline-offset: 2px; }`,
        );
        break;
      case "strikethrough":
        rules.push(
          `::highlight(${key}) { text-decoration: line-through 2px solid ${colorHex}; }`,
        );
        break;
      case "wavy":
        rules.push(
          `::highlight(${key}) { text-decoration: underline wavy 2px ${colorHex}; text-underline-offset: 2px; }`,
        );
        break;
    }
  }
  styleEl.textContent = rules.join("\n");
}

export function clearUserCssHighlights(): void {
  const cssApi = CSS as unknown as { highlights?: Map<string, unknown> };
  if (!cssApi.highlights) return;
  for (const key of Array.from(cssApi.highlights.keys())) {
    if (key.startsWith(REGISTERED_KEYS_PREFIX)) {
      cssApi.highlights.delete(key);
    }
  }
}

/**
 * Resolves all chapter notes in a single canonical `TreeWalker` pass, registers them via
 * `CSS.highlights` with zero DOM mutation, and returns the resolved registry for hit-testing
 * and out-of-flow note icon badges.
 */
export function applyChapterHighlights(
  proseRoot: HTMLElement,
  notes: Note[],
): ResolvedHighlightEntry[] {
  clearUserCssHighlights();
  if (notes.length === 0) return [];

  const { runs, fullText } = collectCanonicalTextRuns(proseRoot);
  if (runs.length === 0) return [];

  const resolved: ResolvedHighlightEntry[] = [];
  const groupedRanges = new Map<string, Range[]>();
  const styleDefs = new Map<string, { style: HighlightStyle; colorHex: string }>();

  for (const note of notes) {
    let parsedAnchor: TextAnchor | null = null;
    try {
      const obj = JSON.parse(note.range_json) as Partial<TextAnchor>;
      if (obj && obj.text_position && obj.text_quote) {
        parsedAnchor = obj as TextAnchor;
      }
    } catch {
      parsedAnchor = null;
    }

    if (!parsedAnchor && note.quote_text.trim()) {
      parsedAnchor = {
        spine_index: note.chapter_index,
        cfi_range: note.cfi ?? null,
        text_position: { start: 0, end: 0 },
        text_quote: { exact: note.quote_text, prefix: "", suffix: "" },
      };
    }

    if (!parsedAnchor) continue;
    const match = resolveAnchorWithSelfHealing(parsedAnchor, runs, fullText);
    if (!match) continue;

    const cssKey = buildHighlightCssKey(note.highlight_style, note.color_hex);
    styleDefs.set(cssKey, {
      style: note.highlight_style,
      colorHex: note.color_hex,
    });
    const list = groupedRanges.get(cssKey) ?? [];
    list.push(match.range);
    groupedRanges.set(cssKey, list);

    resolved.push({
      note,
      range: match.range,
      charLength: Math.max(
        1,
        match.nextAnchor.text_position.end - match.nextAnchor.text_position.start,
      ),
      anchor: match.nextAnchor,
      healed: match.healed,
    });
  }

  ensureDynamicHighlightStyles(styleDefs);

  const cssApi = CSS as unknown as { highlights?: Map<string, unknown> };
  const HighlightCtor = (
    window as unknown as { Highlight?: new (...items: Range[]) => unknown }
  ).Highlight;

  if (cssApi.highlights && HighlightCtor) {
    for (const [key, ranges] of groupedRanges) {
      if (ranges.length > 0) {
        cssApi.highlights.set(key, new HighlightCtor(...ranges));
      }
    }
  }

  return resolved;
}

/**
 * Hit-tests all active resolved highlights at viewport coordinates `(clientX, clientY)`.
 * Returns matching entries sorted by shortest character span first (innermost highlight wins).
 */
export function hitTestHighlights(
  entries: ResolvedHighlightEntry[],
  clientX: number,
  clientY: number,
): ResolvedHighlightEntry[] {
  const hits: ResolvedHighlightEntry[] = [];
  for (const entry of entries) {
    const rects = entry.range.getClientRects();
    for (let i = 0; i < rects.length; i++) {
      const r = rects[i];
      if (
        clientX >= r.left - 2 &&
        clientX <= r.right + 2 &&
        clientY >= r.top - 2 &&
        clientY <= r.bottom + 2
      ) {
        hits.push(entry);
        break;
      }
    }
  }
  hits.sort((a, b) => a.charLength - b.charLength);
  return hits;
}

/**
 * Computes out-of-flow badge pin positions relative to `stageEl` for all notes that have
 * written note content, so badges render in the sibling overlay layer (zero text nodes in prose).
 */
export function computeNoteBadgePins(
  entries: ResolvedHighlightEntry[],
  stageEl: HTMLElement | null,
): NoteBadgePin[] {
  if (!stageEl) return [];
  const stageRect = stageEl.getBoundingClientRect();
  const pins: NoteBadgePin[] = [];

  for (const entry of entries) {
    const hasNoteBody = entry.note.note_content.trim().length > 0;
    if (!hasNoteBody) continue;
    const rects = entry.range.getClientRects();
    if (rects.length === 0) continue;
    const first = rects[0];
    if (
      first.right < stageRect.left ||
      first.left > stageRect.right ||
      first.bottom < stageRect.top ||
      first.top > stageRect.bottom
    ) {
      continue;
    }
    pins.push({
      note: entry.note,
      left: Math.max(4, first.left - stageRect.left - 10),
      top: Math.max(4, first.top - stageRect.top - 6),
      hasNoteBody,
    });
  }
  return pins;
}

export function locateExample(root:HTMLElement,anchor:TextAnchor){
  if (!anchor.text_quote?.exact?.trim() || !anchor.text_position) return null;
  const { runs, fullText } = collectCanonicalTextRuns(root);
  return resolveAnchorWithSelfHealing(anchor, runs, fullText, true)?.range ?? null;
}
