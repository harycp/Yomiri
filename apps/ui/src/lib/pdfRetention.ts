// Bound only idle documents. Live readers and references always retain their leases.
type Idle = {
  refCount: number;
  evictTimer: ReturnType<typeof setTimeout> | null;
};
export function pdfLimit(value: unknown) {
  return typeof value === "number" && [0, 1, 2, 4].includes(value) ? value : 1;
}

export function trimIdle<T extends Idle>(
  cache: Map<string, T>,
  max: number,
  evict: (id: string, item: T) => void,
) {
  const idle = Array.from(cache).filter(([, item]) => item.refCount === 0);
  for (const [id, item] of idle.slice(
    0,
    Math.max(0, idle.length - pdfLimit(max)),
  ))
    evict(id, item);
}

let limit = 1;
const handlers = new Set<() => void>();
export function configurePdfRetention(value: unknown) {
  limit = pdfLimit(value);
  for (const fn of handlers) fn();
}
export function idleLimit() {
  return limit;
}
export function onLimitChange(callback: () => void) {
  handlers.add(callback);
  return () => handlers.delete(callback);
}

// Limit the backing store independently from CSS geometry. Text selection,
// highlights and pen input stay in logical pixels at every zoom.
export function pdfSurface(
  width: number,
  height: number,
  dpr: number,
  maxPixels = 6_000_000,
) {
  if (
    ![width, height, dpr, maxPixels].every(
      (v) => Number.isFinite(v) && v > 0,
    ) ||
    width > 1_000_000 ||
    height > 1_000_000 ||
    maxPixels < 1
  )
    return null;
  const scale = Math.min(
    dpr,
    4096 / Math.max(width, height),
    Math.sqrt(maxPixels / (width * height)),
  );
  const w = Math.max(1, Math.floor(width * scale));
  const h = Math.max(1, Math.floor(height * scale));
  if (w * h > maxPixels) return null;
  return { width: w, height: h, x: w / width, y: h / height };
}

// Only metadata is retained for off-screen pages. Prefix sums make a long
// jump independent of the number of intervening pages.
export function pdfScrollLayout(count: number, estimatedHeight: number) {
  const gap = 16;
  const total =
    Number.isSafeInteger(count) && count > 0 && count < 2 ** 30 ? count : 0;
  const estimate =
    Number.isFinite(estimatedHeight) && estimatedHeight > 0
      ? estimatedHeight
      : 792;
  const measured = new Map<number, number>();
  const tree = new Map<number, number>();
  function measure(index: number, height: number) {
    if (
      !Number.isInteger(index) ||
      index < 0 ||
      index >= total ||
      !Number.isFinite(height) ||
      height <= 0
    )
      return false;
    const delta = height - (measured.get(index) ?? estimate);
    if (delta === 0) return false;
    measured.set(index, height);
    for (let i = index + 1; i <= total; i += i & -i)
      tree.set(i, (tree.get(i) ?? 0) + delta);
    return true;
  }
  function top(index: number) {
    let y = index * (estimate + gap);
    for (let i = index; i > 0; i -= i & -i) y += tree.get(i) ?? 0;
    return y;
  }
  function pageAt(y: number) {
    let lo = 0,
      hi = total;
    while (lo + 1 < hi) {
      const mid = (lo + hi) >>> 1;
      if (top(mid) <= y) lo = mid;
      else hi = mid;
    }
    return lo;
  }
  function windowAt(page: number, viewport: number) {
    const radius = Math.min(
      5,
      Math.max(1, Math.ceil(viewport / (estimate + gap))),
    );
    const first = Math.max(0, Math.min(total - 1, page) - radius);
    const end = Math.min(total, Math.max(0, page) + radius + 2);
    return {
      before: top(first),
      after: top(total) - top(end),
      pages: Array.from({ length: end - first }, (_, i) => first + i),
    };
  }
  return {
    measure,
    top,
    pageAt,
    windowAt,
    gap,
    height: (index: number) => measured.get(index) ?? estimate,
  };
}

const pressureListeners = new Set<() => void>();
export function onReaderIdle(fn: () => void) {
  pressureListeners.add(fn);
  return () => {
    pressureListeners.delete(fn);
  };
}
export function releaseIdleResources() {
  for (const fn of pressureListeners) fn();
}

// Use the destination page geometry before allocating any backing store.
export function pdfFitScale(
  width: number,
  height: number,
  availableWidth: number,
  availableHeight?: number,
) {
  const fit = Math.min(
    availableWidth / width,
    availableHeight === undefined ? Infinity : availableHeight / height,
  );
  return Math.max(0.01, Math.min(2.6, Number(fit.toFixed(3))));
}

// Only warm page metadata on sustained adjacent navigation. Do not decode images,
// run OCR, create canvases or retain document leases for speculative work.
export function pdfLookahead(
  previous: number,
  current: number,
  total: number,
  memoryGiB: number | undefined,
  retention: number,
) {
  const step = current - previous;
  const next = current + step;
  if (
    !retention ||
    Math.abs(step) !== 1 ||
    next < 0 ||
    next >= total ||
    (memoryGiB !== undefined && memoryGiB <= 2)
  )
    return [];
  const further = next + step;
  return (memoryGiB ?? 0) >= 8 &&
    retention >= 2 &&
    further >= 0 &&
    further < total
    ? [next, further]
    : [next];
}
