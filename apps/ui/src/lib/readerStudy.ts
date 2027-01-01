import type { BookSearchMatch, Note, TextAnchor } from "./tauri";

export type StudyView = "search" | "memory" | "assistant";
export type StudySource = "text" | "ocr" | "notes" | "highlights";
export interface StudyRequest {
  start: number;
  through: number;
  fence: number | null;
  prefix: string;
  source: StudySource | "all";
  mode: "phrase" | "keywords" | "fuzzy" | "related";
  query: string;
  related: string[];
  build: boolean;
}
export interface Passage extends Omit<BookSearchMatch, "section_title"> {
  source: StudySource;
  note_id: string | null;
  score: number;
}
export interface Batch {
  hits: Passage[];
  counts: Record<number, number>;
  skipped: number;
  next: number;
}
export interface Citation {
  text: string;
  occurrence_in_section: number;
}
export interface Review {
  source: "text" | "ocr";
  section: number;
  recap: {
    terms: string[];
    sentences: Citation[];
    previous: Citation | null;
    words: number;
  };
}
export interface IndexUsage {
  sections: number;
  bytes: number;
  ocr_bytes: number;
}
export interface ReaderPackage {
  id: string;
  title: string;
  usage: IndexUsage;
}
export interface ModelInfo {
  cancelled: boolean;
  bytes: number;
  terms: string[];
}

export function recallExercises(recap: Review["recap"]) {
  const answers = recap.sentences.map((sentence) => ({
    sentence,
    words: new Set(sentence.text.toLowerCase().match(/[\p{L}\p{N}]+/gu)),
  }));
  return recap.terms.flatMap((term) => {
    const matches = answers.filter((a) => a.words.has(term.toLowerCase()));
    return matches.length
      ? [{ term, answers: matches.map((a) => a.sentence) }]
      : [];
  });
}

const MAX_SECTION_BYTES = 4 * 1024 * 1024;

// Freeze the reading boundary before a drawer can change pagination. Never
// substitute the complete chapter when selection or geometry is unavailable.
export function readBoundary(
  root: HTMLElement | null,
  viewport: HTMLElement | null,
  selection?: Range | null,
) {
  if (!root || !viewport) return { prefix: "", raw: "" };
  const prefix = document.createRange();
  prefix.selectNodeContents(root);
  if (selection && root.contains(selection.endContainer)) {
    prefix.setEnd(selection.endContainer, selection.endOffset);
  } else {
    const box = viewport.getBoundingClientRect();
    if (!box.width || !box.height) return { prefix: "", raw: "" };
    const visible = (r: DOMRect) =>
      r.width > 0 &&
      r.height > 0 &&
      r.left >= box.left - 1 &&
      r.top >= box.top - 1 &&
      r.bottom <= box.bottom + 1 &&
      r.right <= box.right + 1;
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    let end: Node | null = null,
      offset = 0;
    const probe = document.createRange();
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (!node.nodeValue?.trim()) continue;
      probe.selectNodeContents(node);
      const bounds = probe.getBoundingClientRect();
      if (
        bounds.bottom < box.top ||
        bounds.top > box.bottom ||
        bounds.right < box.left ||
        bounds.left > box.right
      )
        continue;
      if (!Array.from(probe.getClientRects()).some(visible)) continue;
      // Find the final fully visible line even for multi-column paragraphs.
      let lo = 0,
        hi = node.nodeValue.length;
      while (lo < hi) {
        const mid = (lo + hi) >> 1;
        probe.setStart(node, mid);
        if (Array.from(probe.getClientRects()).some(visible)) lo = mid + 1;
        else hi = mid;
      }
      if (lo) {
        end = node;
        offset = lo;
      }
    }
    if (!end) return { prefix: "", raw: "" };
    prefix.setEnd(end, offset);
  }
  const raw = prefix.toString();
  const oversized = { prefix: "", raw: "", tooLong: true };
  if (raw.length > MAX_SECTION_BYTES) return oversized;
  // Range.toString joins adjacent paragraphs without any separator.
  const nodes = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const parts: string[] = [];
  let previous: Element | null = null,
    length = 0;
  for (let node = nodes.nextNode(); node; node = nodes.nextNode()) {
    if (!prefix.intersectsNode(node)) break;
    const block =
      node.parentElement?.closest(
        "p,li,td,blockquote,div,h1,h2,h3,h4,h5,h6,section",
      ) ?? null;
    if (previous !== block && length) parts.push(" ");
    previous = block;
    const text = node.nodeValue ?? "";
    parts.push(
      node === prefix.endContainer ? text.slice(0, prefix.endOffset) : text,
    );
    length += text.length;
    if (node === prefix.endContainer) break;
  }
  const text = parts.join("");
  if (
    text.length > MAX_SECTION_BYTES / 3 &&
    new TextEncoder().encode(text).length > MAX_SECTION_BYTES
  )
    return oversized;
  // A selection can end in the middle of a UTF-16 surrogate pair.
  return { prefix: text.replace(/[\uD800-\uDBFF]$/, ""), raw };
}

export function combineBatches(
  current: Batch,
  batch: Batch,
  related: boolean,
): Batch {
  let hits = current.hits.concat(batch.hits);
  if (related) {
    const seen = new Set<string>();
    hits = hits
      .sort((a, b) => b.score - a.score)
      .filter((hit) => {
        const key =
          hit.section_index +
          ":" +
          hit.snippet.trim().replace(/\s+/g, " ").toLowerCase();
        if (seen.has(key)) return false;
        seen.add(key);
        return true;
      });
  }
  return {
    hits: hits.slice(0, related ? 40 : 240),
    counts: { ...current.counts, ...batch.counts },
    skipped: current.skipped + batch.skipped,
    next: batch.next,
  };
}
export function studyRange(
  first: string,
  last: string,
  total: number,
  fence: number | null,
) {
  const start = first === "" ? 0 : Number(first) - 1;
  const through = last === "" ? total - 1 : Number(last) - 1;
  if (
    !Number.isInteger(start) ||
    !Number.isInteger(through) ||
    start < 0 ||
    through < start ||
    through >= total
  )
    return null;
  return { start, through: Math.min(through, fence ?? through) };
}

export function previewStudy(r: StudyRequest): Batch {
  const batch: Batch = {
    counts: {},
    hits: [],
    next: r.through + 1,
    skipped: 0,
  };
  if (r.build || !r.query || !(r.source === "all" || r.source === "text"))
    return batch;
  const at = r.fence ?? r.start;
  if (at < r.start || at > r.through) return batch;
  const needle = r.query.replace(/[.*+?^$()|[\]\\{}]/g, "\\$&");
  for (const match of r.prefix.matchAll(new RegExp(needle, "giu"))) {
    const count = batch.counts[at] ?? 0;
    batch.counts[at] = count + 1;
    if (count < 160)
      batch.hits.push({
        source: "text",
        section_index: at,
        snippet: r.prefix.slice(
          Math.max(0, match.index - 75),
          match.index + match[0].length + 75,
        ),
        match_text: match[0],
        note_id: null,
        score: 1,
        occurrence_in_section: count,
      });
  }
  return batch;
}

// Current chapter annotations need a verified exact anchor. Older or fixed
// layouts without a matching offset become visible on the next section.
export function earlierNote(note: Note, chapter: number, readText: string) {
  if (note.deleted_at || note.chapter_index > chapter) return false;
  if (note.chapter_index < chapter) return true;
  if (!readText || !note.quote_text.trim()) return false;
  try {
    const {
      text_position: { start, end },
      text_quote: { exact },
    } = JSON.parse(note.range_json) as TextAnchor;
    return (
      Number.isInteger(start) &&
      start >= 0 &&
      Number.isInteger(end) &&
      end > start &&
      end <= readText.length &&
      readText.slice(start, end) === exact &&
      exact.trim() === note.quote_text.trim()
    );
  } catch {
    return false;
  }
}
