import type { TocNode, SectionInfo, TextAnchor } from "./tauri";

export type ReferencePoint = {
  book: string;
  index: number;
  anchor?: string | null;
  offset?: number;
  xpath?: string | null;
  noteId?: string;
  noteAnchor?: TextAnchor;
  reflow?: boolean;
};
export type Trail<T> = { past: T[]; future: T[] };
export function emptyTrail<T>(): Trail<T> {
  return { past: [], future: [] };
}
export function visit<T>(trail: Trail<T>, current: T): Trail<T> {
  // Keep the first return point even during a very long reference chain.
  const retained =
    trail.past.length >= 40
      ? [trail.past[0], ...trail.past.slice(-38)]
      : trail.past;
  return { past: [...retained, current], future: [] };
}
export function travel<T>(
  trail: Trail<T>,
  current: T,
  direction: "past" | "future",
) {
  const stack = trail[direction];
  if (!stack.length) return null;
  const other = direction === "past" ? "future" : "past";
  const next = {
    ...trail,
    [direction]: stack.slice(0, -1),
    [other]: [...trail[other].slice(-39), current],
  };
  return { target: stack[stack.length - 1], trail: next };
}

export function sectionNumber(value: string, total: number) {
  if (!Number.isSafeInteger(total) || !/^[0-9]+$/.test(value)) return null;
  const n = Number(value);
  return Number.isSafeInteger(n) && n >= 1 && n <= total ? n - 1 : null;
}

const references =
  /^(?:(?:chapter|bab|appendix)\s+)?(?:[\divxlcdm]+[.:\s–-]+)?(?:daftar (?:pustaka|rujukan|referensi)|bibliografi|kepustakaan|references|bibliography|works cited|literature cited|further reading|referensi|sumber bacaan)(?:\s*[:–-].*)?$/iu;
export function bibliography(toc: TocNode[], sections: SectionInfo[]) {
  const pending = toc.slice().reverse();
  const visited = new Set<TocNode>();
  while (pending.length) {
    const node = pending.pop()!;
    if (visited.has(node)) continue;
    visited.add(node);
    const i = node.section_index;
    if (
      i != null &&
      Number.isInteger(i) &&
      i >= 0 &&
      i < sections.length &&
      references.test(node.label.trim())
    ) {
      const hash = node.href.indexOf("#");
      const anchor = hash < 0 ? null : node.href.slice(hash + 1) || null;
      try {
        return { index: i, anchor: anchor && decodeURIComponent(anchor) };
      } catch {
        return { index: i, anchor };
      }
    }
    for (let j = node.children.length - 1; j >= 0; j--)
      pending.push(node.children[j]);
  }
  const index = sections.findIndex((s) =>
    references.test(s.title?.trim() ?? ""),
  );
  return index >= 0 ? { index, anchor: null } : null;
}

// Only accept the current book's asset protocol or an embedded raster image.
export function localIllustration(src: string, origin: string, book: string) {
  if (/^data:image\/(?:png|jpeg|webp|gif|avif|bmp);base64,/i.test(src))
    return true;
  try {
    const u = new URL(src),
      base = new URL(origin);
    return (
      !u.username &&
      !u.password &&
      u.protocol === base.protocol &&
      u.host === base.host &&
      u.pathname.startsWith("/book/" + encodeURIComponent(book) + "/asset/") &&
      !/%(?:2f|5c|00)/i.test(u.pathname) &&
      !/[\u0000-\u001f\\]/.test(src) &&
      !u.search &&
      !u.hash &&
      !u.pathname.endsWith("/")
    );
  } catch {
    return false;
  }
}
export function previewScale(
  width: number,
  height: number,
  target: number,
  dpr: number,
) {
  if (![width, height, target, dpr].every((n) => Number.isFinite(n) && n > 0))
    return null;
  const scale = Math.min(
    (target * Math.min(2, dpr)) / width,
    Math.sqrt(3_000_000 / (width * height)),
    4096 / Math.max(width, height),
  );
  return scale > 0 && Math.min(width, height) * scale >= 1 ? scale : null;
}

// Re-entering a page while a load is pending must preserve the requested
// offset. Capturing the empty container would otherwise erase the return point.
export function capturePoint(
  point: ReferencePoint,
  reflow: boolean,
  visibleTop?: number,
): ReferencePoint {
  const offset =
    visibleTop != null && Number.isFinite(visibleTop)
      ? Math.max(0, visibleTop)
      : point.offset;
  return { ...point, reflow, offset };
}

export function sameReference(a: ReferencePoint, b: ReferencePoint) {
  return (
    a.book === b.book &&
    a.index === b.index &&
    (a.anchor ?? null) === (b.anchor ?? null) &&
    (a.xpath ?? null) === (b.xpath ?? null) &&
    a.noteId === b.noteId &&
    Boolean(a.reflow) === Boolean(b.reflow) &&
    (a.offset ?? 0) === (b.offset ?? 0)
  );
}
