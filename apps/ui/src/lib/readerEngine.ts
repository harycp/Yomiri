/**
 * Core reflowable reader pagination, precision XPath/CFI location tracking,
 * byte-weighted reading progress, internal link resolution, and anti-drift search highlight utilities.
 *
 * Strictly obeys the Anti-Drift Text Offset Invariant: NEVER mutates DOM TextNodes.
 */

import type { SectionInfo } from "./tauri";

export interface ResolvedInternalLink {
  sectionIndex: number;
  fragment: string | null;
}

export interface VisibleLocation {
  xpath: string;
  cfi: string;
  snippet: string;
}

const BLOCK_TAGS = new Set([
  "p",
  "h1",
  "h2",
  "h3",
  "h4",
  "h5",
  "h6",
  "li",
  "blockquote",
  "pre",
  "figure",
  "tr",
  "dt",
  "dd",
  "section",
  "article",
  "div",
]);

/**
 * Computes a deterministic structural XPath relative to `root` (e.g. `/root/div[2]/p[4]`).
 * Resilient across font size, theme, and viewport changes.
 */
export function getXPathForNode(node: Node, root: HTMLElement): string {
  if (!node || !root || !root.contains(node)) return "";
  const parts: string[] = [];
  let current: Node | null = node;

  while (current && current !== root) {
    const parent: Node | null = current.parentNode;
    if (!parent) break;
    if (current.nodeType !== Node.ELEMENT_NODE) {
      current = parent;
      continue;
    }
    const el = current as Element;
    const tag = el.tagName.toLowerCase();
    const siblings = Array.from(parent.childNodes).filter(
      (n): n is Element =>
        n.nodeType === Node.ELEMENT_NODE &&
        (n as Element).tagName.toLowerCase() === tag,
    );
    const idx = siblings.indexOf(el) + 1;
    parts.unshift(siblings.length > 1 ? `${tag}[${idx}]` : tag);
    current = parent;
  }

  return parts.length > 0 ? `/root/${parts.join("/")}` : "/root";
}

/**
 * Resolves a stored structural XPath back to its DOM element inside `root`.
 */
export function resolveXPath(
  xpath: string | null | undefined,
  root: HTMLElement | null,
): HTMLElement | null {
  if (!xpath || !root) return null;
  let path = xpath.trim();
  if (path === "/root") return root;
  if (path.startsWith("/root/")) {
    path = path.slice("/root/".length);
  } else if (path.startsWith("/body/")) {
    path = path.slice("/body/".length);
  } else {
    return null;
  }

  const segments = path.split("/").filter(Boolean);
  let current: Element = root;
  for (const seg of segments) {
    const match = seg.match(/^([a-zA-Z0-9:-]+)(?:\[(\d+)\])?$/);
    if (!match) return null;
    const tag = match[1].toLowerCase();
    const index = match[2] ? Math.max(0, Number.parseInt(match[2], 10) - 1) : 0;
    const matchingChildren = Array.from(current.children).filter(
      (child) => child.tagName.toLowerCase() === tag,
    );
    const next = matchingChildren[index];
    if (!next) return null;
    current = next;
  }

  return current as HTMLElement;
}

/**
 * A paragraph may span several columns. Keep the saved page when it still
 * contains that paragraph, otherwise follow the paragraph after reflow.
 * Use the freshly measured count, before React commits the new total.
 */
export function resumePageIndex(
  page: number,
  count: number,
  anchor: Element | Range | null,
  viewport: HTMLElement,
  stride: number,
  rtl: boolean,
): number {
  const last = Math.max(0, count - 1);
  const saved = Math.max(0, Math.min(page - 1, last));
  if (!anchor || stride <= 0) return saved;
  const bounds = viewport.getBoundingClientRect();
  let first: number | undefined;
  for (const rect of Array.from(anchor.getClientRects())) {
    if (!rect.width || !rect.height) continue;
    const start = rtl ? bounds.right - rect.right : rect.left - bounds.left;
    const index = Math.floor(
      (start + Math.abs(viewport.scrollLeft) + 2) / stride,
    );
    if (index === saved) return saved;
    first ??= index;
  }
  return first === undefined ? saved : Math.max(0, Math.min(first, last));
}

/**
 * Builds a clean CFI-compatible location identifier for cross-device sync & bookmarks.
 */
export function buildLocationCfi(
  sectionIndex: number,
  xpath: string,
  pageInSection: number,
): string {
  const spineStep = (sectionIndex + 1) * 2;
  const safePath = xpath || "/root";
  return `epubcfi(/6/${spineStep}![${safePath}@p${pageInSection}])`;
}

/**
 * Finds the first block element visible in the reader viewport (works across single/double
 * horizontal multi-column pagination, RTL, vertical-rl, and vertical scroll).
 */
export function findFirstVisibleBlock(
  viewport: HTMLElement,
  proseRoot: HTMLElement,
  mode: "single" | "double" | "scroll",
): VisibleLocation | null {
  const vpRect = viewport.getBoundingClientRect();
  const candidates = proseRoot.querySelectorAll(
    "p, h1, h2, h3, h4, h5, h6, li, blockquote, pre, figure, tr",
  );

  let bestEl: HTMLElement | null = null;
  let bestScore = Number.POSITIVE_INFINITY;

  const list: Element[] =
    candidates.length > 0
      ? Array.from(candidates)
      : Array.from(proseRoot.children);

  for (const raw of list) {
    const el = raw as HTMLElement;
    const tag = el.tagName.toLowerCase();
    if (!BLOCK_TAGS.has(tag)) continue;

    const rect = el.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) continue;

    if (mode === "scroll") {
      // Intersects viewport vertically
      if (rect.bottom >= vpRect.top + 4 && rect.top <= vpRect.bottom) {
        const dist = Math.max(0, rect.top - vpRect.top);
        if (dist < bestScore) {
          bestScore = dist;
          bestEl = el;
          if (rect.top >= vpRect.top - 4) break;
        }
      }
    } else {
      // Paginated horizontal columns: intersects viewport horizontally & vertically
      if (
        rect.right >= vpRect.left + 4 &&
        rect.left <= vpRect.right - 4 &&
        rect.bottom >= vpRect.top &&
        rect.top <= vpRect.bottom
      ) {
        const dist =
          Math.max(0, rect.left - vpRect.left) +
          Math.max(0, rect.top - vpRect.top) * 0.25;
        if (dist < bestScore) {
          bestScore = dist;
          bestEl = el;
        }
      }
    }
  }

  if (!bestEl) return null;
  const xpath = getXPathForNode(bestEl, proseRoot);
  const text =
    visibleExcerpt(bestEl, vpRect) ||
    (bestEl.textContent ?? "").replace(/\s+/g, " ").trim();
  const snippet = text.length > 120 ? `${text.slice(0, 117)}…` : text;
  return { xpath, cfi: "", snippet };
}

// Locate the first visible line even when a single paragraph spans many columns.
// Range measurements are only taken at a settled position, never per scroll event.
function visibleExcerpt(block: HTMLElement, view: DOMRect) {
  const walker = document.createTreeWalker(block, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  const intersects = () =>
    Array.from(range.getClientRects()).some(
      (r) =>
        r.width > 0 &&
        r.height > 0 &&
        r.right > view.left + 1 &&
        r.left < view.right - 1 &&
        r.bottom > view.top + 3 &&
        r.top < view.bottom - 1,
    );
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const value = node.textContent ?? "";
    if (!value.trim()) continue;
    range.selectNodeContents(node);
    if (!intersects()) continue;
    let lo = 0,
      hi = value.length;
    while (hi - lo > 1) {
      const mid = (lo + hi) >>> 1;
      range.setEnd(node, mid);
      if (intersects()) hi = mid;
      else lo = mid;
    }
    const excerpt = value
      .slice(lo, lo + 96)
      .trim()
      .replace(/^[\uDC00-\uDFFF]|[\uD800-\uDBFF]$/g, "");
    if (excerpt) return excerpt;
  }
  return "";
}

export function resumeRange(
  block: Element | null,
  snippet?: string | null,
): Range | null {
  if (!block || !snippet) return null;
  const text = block.textContent ?? "";
  if (text.indexOf(snippet) !== text.lastIndexOf(snippet)) return null;
  const walker = document.createTreeWalker(block, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const start = (node.textContent ?? "").indexOf(snippet);
    if (start < 0) continue;
    const range = document.createRange();
    range.setStart(node, start);
    range.setEnd(node, start + Math.min(48, snippet.length));
    return range;
  }
  return null;
}

/**
 * Calculates true book-wide reading percentage weighted by each chapter's `byte_size`
 * plus the reader's intra-chapter progress ratio (`0.0 .. 1.0`).
 */
export function calculateByteWeightedProgress(
  sections: SectionInfo[],
  currentSection: number,
  intraSectionRatio: number,
): number {
  const count = sections.length;
  if (count <= 0) return 0;

  const clampedIdx = Math.max(0, Math.min(currentSection, count - 1));
  const clampedRatio = Math.max(0, Math.min(intraSectionRatio, 1));

  const totalBytes = sections.reduce(
    (sum, s) => sum + (s.byte_size > 0 ? s.byte_size : 0),
    0,
  );

  if (totalBytes <= 0) {
    // Fallback when format doesn't report per-section byte sizes (e.g. PDF/Comics)
    if (count === 1) return Math.round(clampedRatio * 1000) / 10;
    const raw = ((clampedIdx + clampedRatio) / count) * 100;
    return Math.min(100, Math.max(0, Math.round(raw * 10) / 10));
  }

  let beforeBytes = 0;
  for (let i = 0; i < clampedIdx; i++) {
    beforeBytes += Math.max(sections[i].byte_size, 1);
  }
  const curBytes = Math.max(sections[clampedIdx].byte_size, 1);
  const effectiveTotal = sections.reduce(
    (sum, s) => sum + Math.max(s.byte_size, 1),
    0,
  );

  const pct = ((beforeBytes + curBytes * clampedRatio) / effectiveTotal) * 100;
  return Math.min(100, Math.max(0, Math.round(pct * 10) / 10));
}

/**
 * Resolves a relative EPUB/HTML link href (e.g. `../Text/ch2.xhtml#sec1` or `#note-4`)
 * against the current chapter's href and the book's spine sections.
 */
export function resolveInternalLink(
  currentSectionIndex: number,
  currentSectionHref: string,
  clickedHref: string,
  sections: SectionInfo[],
): ResolvedInternalLink | null {
  const trimmed = clickedHref.trim();
  if (!trimmed) return null;
  const { path, fragment } = splitHrefFragment(trimmed);
  const raw = decodeSafe(path.split("?")[0]).replace(/\\/g, "/");
  // A foreign URL must never become a chapter match via its last filename.
  if (
    /^(?:[a-z][a-z0-9+.-]*:|\/\/)/i.test(raw.trim()) ||
    /[\u0000-\u001f]/.test(raw) ||
    fragment?.includes("\0")
  )
    return null;
  if (!raw) {
    if (
      !Number.isInteger(currentSectionIndex) ||
      currentSectionIndex < 0 ||
      currentSectionIndex >= sections.length
    )
      return null;
    return { sectionIndex: currentSectionIndex, fragment };
  }
  const sectionPath = (href: string) =>
    decodeSafe(href.split(/[?#]/, 1)[0]).replace(/\\/g, "/");
  const base = sectionPath(currentSectionHref);
  const resolved = normalizeArchivePath(
    base.slice(0, base.lastIndexOf("/") + 1),
    raw,
  );
  if (!resolved) return null;
  const lower = resolved.toLowerCase(),
    file = lower.split("/").pop();
  let best = 0,
    candidate = -1;
  for (let i = 0; i < sections.length; i++) {
    const local = normalizeArchivePath("", sectionPath(sections[i].href));
    const folded = local.toLowerCase();
    const rank =
      local === resolved
        ? 3
        : folded === lower
          ? 2
          : folded.split("/").pop() === file
            ? 1
            : 0;
    if (rank > best) {
      best = rank;
      candidate = i;
    } else if (rank === best) candidate = -1;
  }
  if (candidate >= 0) return { sectionIndex: candidate, fragment };
  return null;
}

export function splitHrefFragment(href: string): {
  path: string;
  fragment: string | null;
} {
  const idx = href.indexOf("#");
  if (idx < 0) return { path: href, fragment: null };
  return {
    path: href.slice(0, idx),
    fragment: idx + 1 < href.length ? decodeSafe(href.slice(idx + 1)) : null,
  };
}

function decodeSafe(value: string): string {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

function normalizeArchivePath(baseDir: string, relative: string): string {
  const cleaned = relative;
  const combined =
    cleaned.startsWith("/") || !baseDir
      ? cleaned.replace(/^\/+/, "")
      : `${baseDir.replace(/\/+$/, "")}/${cleaned}`;

  const stack: string[] = [];
  for (const seg of combined.split("/")) {
    if (!seg || seg === ".") continue;
    if (seg === "..") {
      if (!stack.length) return "";
      stack.pop();
    } else {
      stack.push(seg);
    }
  }
  return stack.join("/");
}

/**
 * Locate the chosen occurrence across inline markup without changing book
 * text. Highlight only the cited range so later occurrences stay undisclosed.
 */
export function applyAntiDriftSearchHighlight(
  proseRoot: HTMLElement,
  query: string,
  targetOccurrence = 0,
): Range | null {
  clearAntiDriftSearchHighlight();
  if (!query.trim()) return null;
  const walker = document.createTreeWalker(proseRoot, NodeFilter.SHOW_TEXT);
  const chunks: string[] = [];
  const positions: { node: Node; offset: number }[] = [];
  let length = 0;
  let previous: Element | null = null;
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const value = node.nodeValue;
    if (!value) continue;
    const block =
      node.parentElement?.closest(
        "p,li,td,blockquote,div,h1,h2,h3,h4,h5,h6,section",
      ) ?? null;
    if (previous !== block && length) {
      chunks.push(" ");
      length++;
    }
    previous = block;
    positions.push({ node, offset: length });
    chunks.push(value);
    length += value.length;
  }
  const pattern = query
    .trim()
    .split(/\s+/)
    .map((s) => s.replace(/[.*+?^$()|[\]\\{}]/g, "\\$&"))
    .join("\\s+");
  const matches = chunks.join("").matchAll(new RegExp(pattern, "giu"));
  let seen = 0;
  for (const match of matches) {
    if (seen++ !== targetOccurrence) continue;
    const start = match.index,
      end = start + match[0].length;
    let first = positions.length - 1;
    while (first >= 0 && positions[first].offset >= end) first--;
    const b = positions[first];
    while (first >= 0 && positions[first].offset > start) first--;
    const a = positions[first];
    if (!a || !b) return null;
    const range = document.createRange();
    range.setStart(a.node, start - a.offset);
    range.setEnd(b.node, end - b.offset);
    if (CSS.highlights && typeof Highlight !== "undefined") {
      CSS.highlights.set("hr-search-active", new Highlight(range));
    }
    return range;
  }
  return null;
}

export function clearAntiDriftSearchHighlight(): void {
  const cssApi = CSS as unknown as {
    highlights?: Map<string, unknown>;
  };
  cssApi.highlights?.delete("hr-search-hit");
  cssApi.highlights?.delete("hr-search-active");
}

/**
 * Smooth cubic-out horizontal/vertical page-turn scroll animation (fixed 180ms duration).
 */
export function animateContainerScroll(
  el: HTMLElement,
  targetLeft: number,
  targetTop: number,
  durationMs = 170,
): () => void {
  const startLeft = el.scrollLeft;
  const startTop = el.scrollTop;
  const dx = targetLeft - startLeft;
  const dy = targetTop - startTop;

  if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5) {
    el.scrollLeft = targetLeft;
    el.scrollTop = targetTop;
    return () => {};
  }

  let rafId: number | null = null;
  let startTime: number | null = null;

  const step = (now: number) => {
    if (startTime === null) startTime = now;
    const t = Math.min(1, (now - startTime) / durationMs);
    const eased = 1 - (1 - t) * (1 - t) * (1 - t);
    el.scrollLeft = startLeft + dx * eased;
    el.scrollTop = startTop + dy * eased;
    if (t < 1) {
      rafId = requestAnimationFrame(step);
    } else {
      el.scrollLeft = targetLeft;
      el.scrollTop = targetTop;
      rafId = null;
    }
  };

  rafId = requestAnimationFrame(step);
  return () => {
    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
  };
}
