import { pdfSurface } from "./pdfRetention";
import * as pdfjsLib from "pdfjs-dist";
import pdfWorkerUrl from "pdfjs-dist/build/pdf.worker.min.mjs?url";
import { buildYomiriUrl, readBookRawBytes, saveBookCover } from "./tauri";

pdfjsLib.GlobalWorkerOptions.workerSrc = pdfWorkerUrl;

export type PdfLoadingTask = ReturnType<typeof pdfjsLib.getDocument>;

export interface LoadedPdf {
  doc: pdfjsLib.PDFDocumentProxy;
  task: PdfLoadingTask;
}

/**
 * Opens a vault PDF. First tries the streaming `yomiri` protocol (HTTP range);
 * if the WebView blocks the fetch for any reason, falls back to the binary IPC
 * channel so a PDF can never fail with "Failed to fetch".
 */
export async function loadPdfDocument(
  bookId: string,
  protocolOrigin: string,
): Promise<LoadedPdf> {
  const url = buildYomiriUrl(protocolOrigin, `book/${bookId}/raw`);
  const root = new URL("/pdf/", window.location.href).href;
  const resources = {
    cMapUrl: root + "cmaps/",
    cMapPacked: true,
    standardFontDataUrl: root + "standard_fonts/",
    wasmUrl: root + "wasm/",
    iccUrl: root + "iccs/",
  };
  const streamTask = pdfjsLib.getDocument({ url, ...resources });
  try {
    const doc = await streamTask.promise;
    return { doc, task: streamTask };
  } catch {
    void streamTask.destroy().catch(() => undefined);
    const bytes = await readBookRawBytes(bookId);
    const dataTask = pdfjsLib.getDocument({ data: bytes, ...resources });
    try {
      const doc = await dataTask.promise;
      return { doc, task: dataTask };
    } catch (error) {
      await dataTask.destroy().catch(() => undefined);
      throw error;
    }
  }
}

/** Renders page 1 of a PDF to a compact JPEG data URL used as the shelf cover. */
export async function renderPdfCoverDataUrl(
  doc: pdfjsLib.PDFDocumentProxy,
): Promise<string | null> {
  const page = await doc.getPage(1);
  const base = page.getViewport({ scale: 1 });
  const size = pdfSurface(base.width, base.height, 1.2, 360 * 720);
  if (!size) return null;
  const scale = Math.min(1.2, 360 / base.width, 720 / base.height);
  const vp = page.getViewport({ scale });
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.floor(vp.width));
  canvas.height = Math.max(1, Math.floor(vp.height));
  try {
    const ctx = canvas.getContext("2d");
    if (!ctx) return null;
    ctx.fillStyle = "#ffffff";
    ctx.fillRect(0, 0, canvas.width, canvas.height);
    await page.render({ canvasContext: ctx, viewport: vp, canvas }).promise;
    return canvas.toDataURL("image/jpeg", 0.84);
  } finally {
    canvas.width = canvas.height = 0;
  }
}

/** Background cover extraction for PDFs imported without an embedded cover. */
export async function generateMissingPdfCover(
  bookId: string,
  protocolOrigin: string,
): Promise<boolean> {
  let loaded: LoadedPdf | null = null;
  try {
    loaded = await loadPdfDocument(bookId, protocolOrigin);
    const dataUrl = await renderPdfCoverDataUrl(loaded.doc);
    if (!dataUrl) return false;
    const hash = await saveBookCover(bookId, dataUrl);
    return Boolean(hash);
  } catch {
    return false;
  } finally {
    if (loaded) void loaded.task.destroy().catch(() => undefined);
  }
}
