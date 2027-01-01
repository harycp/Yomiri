import { pathRules, ruledTable, type Grid } from "./pdfGrid";
/** Bounded local rendering for the adaptive reader. Images never leave the PDF worker/WebView. */
import {
  OPS,
  Util,
  type PDFDocumentProxy,
  type PDFPageProxy,
} from "pdfjs-dist";
import {
  composeAdaptive,
  continueParagraph,
  formulaRegions,
  joinRegion,
  scanAtoms,
  type Crop,
  type Region,
} from "./pdfAdaptive";
import {
  readPdfLayout,
  usableRecognition,
  type PdfLayout,
  type PdfReflowDocumentProfile,
  type ProjectedAtom,
} from "./pdfReflowEngine";
import type { OcrPageResult } from "./tauri";
import { tr } from "./i18n";

export { preferFullScan } from "./pdfAdaptive";

const maxFigures = 12;
// Cache only recognized lines for recent pages of the live document. Neither
// image buffers nor partial page results belong in the persistent OCR index.
const recentRegions = new WeakMap<
  PDFDocumentProxy,
  Map<number, ProjectedAtom[]>
>();
const fullPage = ({ width, height }: PdfLayout): Region => ({
  x: 0,
  y: 0,
  width,
  height,
  kind: "page",
});

function bound(r: Region, layout: PdfLayout) {
  const x = Math.max(0, r.x),
    y = Math.max(0, r.y);
  return {
    ...r,
    x,
    y,
    width: Math.min(layout.width, r.x + r.width) - x,
    height: Math.min(layout.height, r.y + r.height) - y,
  };
}

// The page viewport maps PDF user units (including rotation and crop box) to
// the same top-down coordinates as the text layer. Track nested graphics states.
export async function pageRegions(
  page: PDFPageProxy,
  layout: PdfLayout,
  signal?: AbortSignal,
) {
  signal?.throwIfAborted();
  const grids: Grid[] = [];
  const list = await page.getOperatorList();
  signal?.throwIfAborted();
  const fallback = () => ({
    regions: [fullPage(layout)],
    complex: true,
    grids: [],
  });
  if (list.fnArray.length > 150000) return fallback();
  let strokes = 0;
  let matrix = page.getViewport({
    scale: 1,
    rotation: layout.rotation,
  }).transform;
  const stack: number[][] = [];
  const images: Region[] = [];
  const paths: Region[] = [];
  let complex = false;
  for (let i = 0; i < list.fnArray.length; i++) {
    const op = list.fnArray[i],
      args = list.argsArray[i];
    if (op === OPS.save || op === OPS.paintFormXObjectBegin) {
      if (stack.length > 512) return fallback();
      stack.push(matrix);
      if (op === OPS.paintFormXObjectBegin && args[0])
        matrix = Util.transform(matrix, args[0]);
    } else if (op === OPS.restore || op === OPS.paintFormXObjectEnd) {
      matrix = stack.pop() ?? matrix;
    } else if (op === OPS.transform) matrix = Util.transform(matrix, args);
    else {
      const path = op === OPS.constructPath;
      if (
        op === OPS.paintImageXObjectRepeat ||
        op === OPS.paintInlineImageXObjectGroup
      )
        complex = true;
      if (
        !path &&
        op !== OPS.paintImageXObject &&
        op !== OPS.paintInlineImageXObject &&
        op !== OPS.paintImageMaskXObject
      )
        continue;
      if (path && (!args[2] || args[0] === OPS.endPath)) continue;
      const rect = path ? args[2] : [0, 0, 1, 1];
      const box = [Infinity, Infinity, -Infinity, -Infinity];
      Util.axialAlignedBoundingBox(rect, matrix, box);
      const [left, top, right, bottom] = box;
      const r = bound(
        {
          x: left,
          y: top,
          width: right - left,
          height: bottom - top,
          kind: path ? "diagram" : "image",
        },
        layout,
      );
      if (
        ![r.x, r.y, r.width, r.height].every(Number.isFinite) ||
        r.width < 0 ||
        r.height < 0
      )
        continue;
      if (path) {
        if (++strokes > 4096 || paths.length >= 128) return fallback();
        r.rules = pathRules(args[1]?.[0], matrix) ?? undefined;
        // Discard only simple page-sized background frames. Large charts
        // and tables still contain information and need analysis or a preview.
        if (
          r.width * r.height > layout.width * layout.height * 0.85 &&
          r.rules?.length === 4 &&
          r.rules.every(
            (line) =>
              line.to - line.from >=
              (line.vertical ? r.height : r.width) - 1.25,
          )
        )
          continue;
        joinRegion(paths, r, 3);
      } else if (r.width > 18 && r.height > 14) {
        joinRegion(images, r);
        if (images.length > maxFigures) return fallback();
      }
    }
  }
  if (complex) return fallback();
  const result: Region[] = [...images];
  const inTable = new Set<ProjectedAtom>();
  for (const p of paths) {
    if (p.width < 32 || p.height < 18) continue;
    const grid =
      p.rules &&
      p.rules.length >= 6 &&
      grids.length < 12 &&
      !images.some(
        (image) =>
          image.x < p.x + p.width &&
          image.x + image.width > p.x &&
          image.y < p.y + p.height &&
          image.y + image.height > p.y,
      )
        ? ruledTable(p.rules, layout.atoms, layout.atoms[0]?.fontSize ?? 12)
        : null;
    if (grid && grid.members.every((a) => !inTable.has(a))) {
      grids.push(grid);
      for (const a of grid.members) inTable.add(a);
      continue;
    }
    if ((p.rules?.length ?? 0) >= 6) complex = true;
    const padded = bound(
      {
        ...p,
        x: p.x - 3,
        y: p.y - 3,
        width: p.width + 6,
        height: p.height + 6,
      },
      layout,
    );
    joinRegion(result, padded);
  }
  const bars = paths.flatMap((p) =>
    p.height <= 1.5 && p.rules?.length === 1 ? p.rules : [],
  );
  const formulas = formulaRegions(
    inTable.size
      ? { ...layout, atoms: layout.atoms.filter((a) => !inTable.has(a)) }
      : layout,
    bars,
  );
  for (const formula of formulas) joinRegion(result, bound(formula, layout));
  const regions = result.filter((r) => r.width > 0 && r.height > 0);
  const totalArea = regions.reduce((area, r) => area + r.width * r.height, 0);
  if (
    formulas.length > maxFigures ||
    regions.length > maxFigures ||
    totalArea > 1.5 * layout.width * layout.height
  )
    return fallback();
  return { regions, complex, grids };
}

function hasTextRows(ctx: CanvasRenderingContext2D) {
  const { width, height } = ctx.canvas;
  const pixels = ctx.getImageData(0, 0, width, height).data;
  let rows = 0,
    ink = 0;
  for (let y = 0; y < height; y++) {
    let dark = 0;
    for (let x = 0; x < width; x += 2) {
      const i = 4 * (y * width + x);
      if (pixels[i] + pixels[i + 1] + pixels[i + 2] < 480) dark++;
    }
    if (dark > width * 0.02 && dark < width * 0.35) ink++;
    else {
      if (ink >= 4 && ink < height / 3) rows++;
      ink = 0;
    }
  }
  return rows >= 2;
}

async function readRegion(
  canvas: HTMLCanvasElement,
  r: Region,
  signal: AbortSignal,
) {
  const blob = await new Promise<Blob | null>((resolve) =>
    canvas.toBlob(resolve),
  );
  if (!blob || signal.aborted) return [];
  const { recognizePdfRegion } = await import("./pdfOcr");
  const lines = await recognizePdfRegion(
    new Uint8Array(await blob.arrayBuffer()),
    signal,
  );
  const sx = r.width / canvas.width,
    sy = r.height / canvas.height;
  return lines
    .filter(
      ({ confidence, text, bbox: { x0, y0, x1, y1 } }) =>
        confidence >= 55 &&
        usableRecognition(text) &&
        [x0, y0, x1, y1].every(Number.isFinite) &&
        x0 >= 0 &&
        x1 > x0 &&
        x1 <= canvas.width &&
        y0 >= 0 &&
        y1 > y0 &&
        y1 <= canvas.height,
    )
    .map((line) => {
      const { x0, y0, x1, y1 } = line.bbox;
      const height = (y1 - y0) * sy;
      return {
        str: line.text.trim(),
        x: r.x + x0 * sx,
        y: r.y + y0 * sy,
        width: (x1 - x0) * sx,
        height,
        fontSize: height,
        bold: false,
        italic: false,
        rtl: /^[\u0590-\u08ff]/u.test(line.text.trim()),
      };
    });
}

async function renderRegions(
  page: PDFPageProxy,
  layout: PdfLayout,
  regions: Region[],
  allowRecognition: boolean,
  signal: AbortSignal,
) {
  const crops: Crop[] = [];
  const recognized: ProjectedAtom[] = [];
  let uncertain = false;
  if (!regions.length) return { crops, recognized, uncertain };
  signal.throwIfAborted();
  const viewport = page.getViewport({
    scale: Math.min(3, 1800 / Math.max(layout.width, layout.height)),
    rotation: layout.rotation,
  });
  if (
    ![layout.width, layout.height, viewport.width, viewport.height].every(
      (n) => Number.isFinite(n) && n > 0,
    ) ||
    Math.max(viewport.width, viewport.height) > 1801
  )
    throw new Error("Invalid page size");
  const canvas = document.createElement("canvas");
  const tile = document.createElement("canvas");
  canvas.width = Math.ceil(viewport.width);
  canvas.height = Math.ceil(viewport.height);
  const ctx = tile.getContext("2d", { willReadFrequently: true });
  if (!ctx) throw new Error("Canvas unavailable");
  let task: ReturnType<PDFPageProxy["render"]> | undefined;
  const cancel = () => task?.cancel();
  try {
    task = page.render({ canvas, viewport });
    signal.addEventListener("abort", cancel, { once: true });
    await task.promise;
    signal.throwIfAborted();
    let budget = 2;
    for (const r of regions) {
      const x = Math.floor((r.x * canvas.width) / layout.width);
      const y = Math.floor((r.y * canvas.height) / layout.height);
      const right = Math.ceil(((r.x + r.width) * canvas.width) / layout.width);
      const bottom = Math.ceil(
        ((r.y + r.height) * canvas.height) / layout.height,
      );
      tile.width = Math.max(1, Math.min(canvas.width, right) - x);
      tile.height = Math.max(1, Math.min(canvas.height, bottom) - y);
      ctx.drawImage(canvas, -x, -y);
      const label =
        r.kind === "formula"
          ? tr("Rumus asli")
          : r.kind === "page"
            ? tr("Halaman asli")
            : tr("Ilustrasi asli");
      const data = tile.toDataURL("image/jpeg", 0.91);
      if (!data.startsWith("data:image/jpeg;base64,"))
        throw new Error("Invalid crop");
      crops.push({
        ...r,
        figure: { label, data, width: tile.width, height: tile.height },
      });
      if (
        allowRecognition &&
        r.kind === "image" &&
        budget &&
        tile.width > 150 &&
        tile.height > 55 &&
        hasTextRows(ctx)
      ) {
        budget--;
        try {
          recognized.push(...(await readRegion(tile, r, signal)));
        } catch {
          uncertain = true;
        }
        signal.throwIfAborted();
      }
    }
    return { crops, recognized, uncertain };
  } finally {
    signal.removeEventListener("abort", cancel);
    canvas.width = canvas.height = tile.width = tile.height = 0;
  }
}

export async function renderAdaptivePage(
  doc: PDFDocumentProxy,
  layout: PdfLayout,
  profile: PdfReflowDocumentProfile,
  scan: OcrPageResult | null,
  signal: AbortSignal,
) {
  signal.throwIfAborted();
  const index = layout.digital.pageIndex;
  const page = await doc.getPage(index + 1);
  const cached =
    scan && page.rotate === layout.rotation ? scanAtoms(layout, scan) : [];
  signal.throwIfAborted();
  const { regions, complex, grids } = await pageRegions(page, layout, signal);
  signal.throwIfAborted();
  if (!regions.length && !layout.atoms.length && !cached.length)
    regions.push(fullPage(layout));
  const recent = recentRegions.get(doc) ?? new Map<number, ProjectedAtom[]>();
  const previousLines = !scan ? recent.get(index) : undefined;
  const rendered = await renderRegions(
    page,
    layout,
    regions,
    !scan && !previousLines && !layout.digital.needsRecognition,
    signal,
  );
  signal.throwIfAborted();
  if (rendered.recognized.length && !rendered.uncertain) {
    recent.set(index, rendered.recognized);
    if (recent.size > 4) recent.delete(recent.keys().next().value!);
    recentRegions.set(doc, recent);
  }
  const result = composeAdaptive(
    layout,
    profile,
    rendered.crops,
    [...cached, ...(previousLines ?? rendered.recognized)],
    grids,
  );
  if (index && /^<p>(?:<(?:em|strong)>)*\p{Ll}/u.test(result.html)) {
    const previous = await readPdfLayout(doc, index - 1, profile);
    signal.throwIfAborted();
    result.html = continueParagraph(previous, result.html);
  }
  const incompleteScan = Boolean(
    scan && (!cached.length || cached.length < scan.lines.length),
  );
  return {
    ...result,
    incompleteScan,
    uncertain:
      result.uncertain ||
      complex ||
      rendered.uncertain ||
      incompleteScan ||
      result.figures < rendered.crops.length,
  };
}
