import {
  idleLimit,
  trimIdle,
  onLimitChange,
  onReaderIdle,
} from "./pdfRetention";
import { tr } from "./i18n";
import type * as pdfjsLib from "pdfjs-dist";
import { OPS } from "pdfjs-dist";
import { loadPdfDocument, type LoadedPdf } from "./pdfCoverGenerator";

interface CacheEntry {
  promise: Promise<LoadedPdf>;
  loaded: LoadedPdf | null;
  refCount: number;
  evictTimer: ReturnType<typeof setTimeout> | null;
}

const EVICT_GRACE_MS = 12_000;
const cache = new Map<string, CacheEntry>();
function releaseIdle(id: string, entry: CacheEntry) {
  if (cache.get(id) !== entry || entry.refCount) return;
  if (entry.evictTimer != null) clearTimeout(entry.evictTimer);
  cache.delete(id);
  if (entry.loaded) void entry.loaded.task.destroy().catch(() => undefined);
}
function trim() {
  trimIdle(cache, document.hidden ? 0 : idleLimit(), releaseIdle);
}
const unsubscribe = onLimitChange(trim);
const releaseUnused = () => trimIdle(cache, 0, releaseIdle);
const offIdle = onReaderIdle(releaseUnused);
if (import.meta.hot)
  import.meta.hot.dispose(() => {
    unsubscribe();
    offIdle();
    releaseUnused();
  });

export interface AcquiredPdf {
  doc: pdfjsLib.PDFDocumentProxy;
  release: () => void;
}

/**
 * Ref-counted shared `PDFDocumentProxy` cache so switching between Fixed PDF mode
 * and PDF Reflow mode is instantaneous without re-fetching or destroying active workers.
 */
export async function acquirePdfDocument(
  bookId: string,
  protocolOrigin: string,
): Promise<AcquiredPdf> {
  const key = JSON.stringify([protocolOrigin, bookId]);
  let entry = cache.get(key);
  if (!entry) {
    const promise = loadPdfDocument(bookId, protocolOrigin);
    entry = {
      promise,
      loaded: null,
      refCount: 0,
      evictTimer: null,
    };
    cache.set(key, entry);
    promise
      .then((loaded) => {
        const cur = cache.get(key);
        if (cur && cur === entry) {
          cur.loaded = loaded;
        }
      })
      .catch(() => {
        if (cache.get(key) === entry) {
          cache.delete(key);
        }
      });
  }

  if (entry.evictTimer != null) {
    clearTimeout(entry.evictTimer);
    entry.evictTimer = null;
  }
  entry.refCount += 1;

  let released = false;
  const release = () => {
    if (released) return;
    released = true;
    const cur = cache.get(key);
    if (!cur || cur !== entry) return;
    cur.refCount = Math.max(0, cur.refCount - 1);
    if (cur.refCount === 0 && !cur.evictTimer) {
      // Insertion order is the last release order, independent of creation.
      cache.delete(key);
      cache.set(key, cur);
      cur.evictTimer = setTimeout(() => releaseIdle(key, cur), EVICT_GRACE_MS);
      trim();
    }
  };

  try {
    const loaded = await entry.promise;
    return { doc: loaded.doc, release };
  } catch (err) {
    release();
    throw err;
  }
}

/** A scan can contain a small selectable stamp or watermark. Check the area
 * covered by image draws only for sparse pages, keeping normal text pages cheap. */
export async function hasPageSizedImage(
  doc: pdfjsLib.PDFDocumentProxy,
  pageNumber: number,
) {
  const page = await doc.getPage(pageNumber);
  const [x0, y0, x1, y1] = page.view;
  const area = Math.abs((x1 - x0) * (y1 - y0));
  const ops = await page.getOperatorList();
  let scale = 1;
  const stack: number[] = [];
  for (let i = 0; i < ops.fnArray.length; i++) {
    const op = ops.fnArray[i];
    if (op === OPS.save) stack.push(scale);
    else if (op === OPS.restore) scale = stack.pop() ?? 1;
    else if (op === OPS.transform) {
      const [a, b, c, d] = ops.argsArray[i];
      scale *= Math.abs(a * d - b * c);
    } else if (
      (op === OPS.paintImageXObject || op === OPS.paintInlineImageXObject) &&
      scale > area * 0.55
    )
      return true;
  }
  return false;
}

/**
 * Renders a PDF page (1-based `pageNumber`) onto an offscreen canvas at high legibility
 * (up to 2400px long edge) and encodes it as PNG bytes for native local offline OCR.
 */
export async function renderPdfPageToPngBytes(
  doc: pdfjsLib.PDFDocumentProxy,
  pageNumber: number,
  targetScale = 2.2,
  signal?: AbortSignal,
): Promise<{ bytes: Uint8Array; width: number; height: number }> {
  const page = await doc.getPage(pageNumber);
  signal?.throwIfAborted();
  const baseVp = page.getViewport({ scale: 1 });
  const maxDim = Math.max(baseVp.width, baseVp.height, 1);
  // Upscale small originals enough to recover fine print, even on low-DPI devices.
  const cappedScale = Math.min(
    Math.max(targetScale, 1800 / maxDim),
    2400 / maxDim,
  );
  const vp = page.getViewport({ scale: cappedScale });

  if (
    ![vp.width, vp.height].every(
      (n) => Number.isFinite(n) && n > 0 && n <= 2400.01,
    )
  )
    throw new RangeError("Invalid page size");
  const width = Math.max(1, Math.floor(vp.width));
  const height = Math.max(1, Math.floor(vp.height));
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;

  let task: ReturnType<typeof page.render> | undefined;
  const cancel = () => task?.cancel();
  try {
    const ctx = canvas.getContext("2d");
    if (!ctx) {
      throw new Error(tr("Kanvas 2D tidak tersedia untuk pemindaian OCR."));
    }

    ctx.fillStyle = "#ffffff";
    ctx.fillRect(0, 0, width, height);
    task = page.render({ canvasContext: ctx, viewport: vp, canvas });
    signal?.addEventListener("abort", cancel, { once: true });
    await task.promise;
    signal?.throwIfAborted();

    const blob = await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob((b) => {
        if (b) resolve(b);
        else reject(new Error(tr("Gagal mengonversi halaman PDF ke PNG.")));
      }, "image/png");
    });
    signal?.throwIfAborted();
    const arrayBuf = await blob.arrayBuffer();
    return { bytes: new Uint8Array(arrayBuf), width, height };
  } finally {
    signal?.removeEventListener("abort", cancel);
    canvas.width = canvas.height = 0;
  }
}
