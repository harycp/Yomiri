/**
 * Spatial 6-Stage PDF Reflow Engine (Multi-Column XY-Cut, Running Header/Footer Stripper,
 * Character-Weighted Typography Classifier, Smart De-Hyphenation & Offline OCR Fallback).
 *
 * Produces clean semantic HTML (`<h1>`–`<h3>`, `<p>`, `<ul>`, `<ol>`, `<strong>`, `<em>`)
 * that flows directly inside haread's Reflowable Reader stage so users enjoy full Quiet Ivory
 * typography presets, paper themes, 5-stage Reading Aids, and `CSS.highlights` on any PDF.
 */

import type * as pdfjsLib from "pdfjs-dist";
import type { OcrPageResult } from "./tauri";

export interface PdfReflowDocumentProfile {
  bodyFontSize: number;
  h1Threshold: number;
  h2Threshold: number;
  h3Threshold: number;
  repeatedEdgeSignatures: Set<string>;
}

export interface PdfReflowPageResult {
  pageIndex: number; // 0-based
  html: string;
  plainText: string;
  charCount: number;
  isScannedLikely: boolean;
  usedOcr: boolean;
}

interface ProjectedAtom {
  str: string;
  x: number;
  y: number; // top-down viewport Y (baseline/top)
  width: number;
  height: number;
  fontSize: number;
  bold: boolean;
  italic: boolean;
  hasEOL: boolean;
}

interface TextLine {
  x: number;
  right: number;
  y: number;
  height: number;
  fontSize: number;
  boldRatio: number;
  italicRatio: number;
  text: string;
  html: string;
  colLeft: number;
  colRight: number;
}

interface RawTextItem {
  str?: string;
  transform?: number[];
  width?: number;
  height?: number;
  fontName?: string;
  hasEOL?: boolean;
}

interface RawTextStyle {
  fontFamily?: string;
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function isCjkChar(ch: string): boolean {
  if (!ch) return false;
  const code = ch.codePointAt(0) ?? 0;
  return (
    (code >= 0x3000 && code <= 0x30ff) ||
    (code >= 0x3400 && code <= 0x9fff) ||
    (code >= 0xac00 && code <= 0xd7af) ||
    (code >= 0xf900 && code <= 0xfaff) ||
    (code >= 0xff00 && code <= 0xffef)
  );
}

function normalizeEdgeSignature(text: string): string {
  return text
    .replace(/\d+/g, "#")
    .replace(/\s+/g, " ")
    .trim()
    .toLowerCase();
}

function isStandalonePageNumber(text: string): boolean {
  const t = text.trim();
  if (!t || t.length > 24) return false;
  return (
    /^[-–—•·\s]*\d{1,5}[-–—•·\s]*$/.test(t) ||
    /^(page|hal\.?|halaman|p\.?)\s*\d{1,5}(\s*(\/|of|dari)\s*\d{1,5})?$/i.test(
      t,
    ) ||
    /^[ivxlcdm]{1,7}$/i.test(t)
  );
}

function extractPageAtoms(
  items: RawTextItem[],
  styles: Record<string, RawTextStyle>,
  viewport: pdfjsLib.PageViewport,
): ProjectedAtom[] {
  const atoms: ProjectedAtom[] = [];
  for (const item of items) {
    const str = item.str ?? "";
    const tr = item.transform;
    if (!tr || tr.length < 6) {
      if (item.hasEOL && atoms.length > 0) {
        atoms[atoms.length - 1].hasEOL = true;
      }
      continue;
    }

    // Project origin & baseline-end through viewport so 90°/180°/270° rotated PDFs stay upright!
    const [vx, vy] = viewport.convertToViewportPoint(tr[4], tr[5]);
    const fontScale = Math.hypot(tr[0], tr[1]) || Math.hypot(tr[2], tr[3]) || 12;
    const rawH = Math.abs(item.height ?? 0) || fontScale;
    const rawW = Math.abs(item.width ?? 0);

    // Handle empty EOL items cleanly without losing line break signals
    if (str.length === 0) {
      if (item.hasEOL && atoms.length > 0) {
        atoms[atoms.length - 1].hasEOL = true;
      }
      continue;
    }

    const fontMeta =
      `${item.fontName ?? ""} ${styles[item.fontName ?? ""]?.fontFamily ?? ""}`.toLowerCase();
    const bold =
      fontMeta.includes("bold") ||
      fontMeta.includes("black") ||
      fontMeta.includes("heavy") ||
      fontMeta.includes("semibold") ||
      fontMeta.includes("demi");
    const italic =
      fontMeta.includes("italic") ||
      fontMeta.includes("oblique") ||
      fontMeta.includes("slant");

    atoms.push({
      str,
      x: vx,
      y: vy - rawH * 0.85,
      width: Math.max(rawW, str.length * fontScale * 0.25),
      height: Math.max(rawH, 4),
      fontSize: Math.max(fontScale, 4),
      bold,
      italic,
      hasEOL: Boolean(item.hasEOL),
    });
  }
  return atoms;
}

/**
 * Stage 1: Samples up to 12 pages across the PDF to establish the true character-weighted
 * body font size and detect recurring running headers / footers.
 */
export async function analyzePdfDocumentProfile(
  doc: pdfjsLib.PDFDocumentProxy,
): Promise<PdfReflowDocumentProfile> {
  const numPages = doc.numPages;
  const sampleCount = Math.min(numPages, 12);
  const samplePages = new Set<number>();
  for (let i = 0; i < sampleCount; i++) {
    const p = Math.min(
      numPages,
      Math.max(1, Math.round(1 + (i * Math.max(0, numPages - 1)) / Math.max(1, sampleCount - 1))),
    );
    samplePages.add(p);
  }

  const fontHistogram = new Map<number, number>();
  const edgeCounts = new Map<string, number>();

  for (const pageNum of samplePages) {
    try {
      const page = await doc.getPage(pageNum);
      const vp = page.getViewport({ scale: 1 });
      const tc = await page.getTextContent();
      const atoms = extractPageAtoms(
        tc.items as RawTextItem[],
        (tc.styles ?? {}) as Record<string, RawTextStyle>,
        vp,
      );

      const seenOnThisPage = new Set<string>();
      for (const atom of atoms) {
        const trimmed = atom.str.trim();
        if (!trimmed) continue;
        const bucket = Math.round(atom.fontSize * 2) / 2;
        fontHistogram.set(bucket, (fontHistogram.get(bucket) ?? 0) + trimmed.length);

        const relY = atom.y / Math.max(vp.height, 1);
        if (relY < 0.09 || relY > 0.91) {
          const sig = normalizeEdgeSignature(trimmed);
          if (sig.length >= 2 && sig.length <= 80) {
            seenOnThisPage.add(sig);
          }
        }
      }
      for (const sig of seenOnThisPage) {
        edgeCounts.set(sig, (edgeCounts.get(sig) ?? 0) + 1);
      }
    } catch {
      // Ignore single-page probe failure
    }
  }

  let bodyFontSize = 11.5;
  let maxChars = 0;
  for (const [size, count] of fontHistogram.entries()) {
    if (count > maxChars) {
      maxChars = count;
      bodyFontSize = size;
    }
  }

  const repeatedEdgeSignatures = new Set<string>();
  const minEdgePages = Math.max(2, Math.ceil(samplePages.size * 0.3));
  for (const [sig, count] of edgeCounts.entries()) {
    if (count >= minEdgePages) {
      repeatedEdgeSignatures.add(sig);
    }
  }

  return {
    bodyFontSize,
    h1Threshold: bodyFontSize * 1.52,
    h2Threshold: bodyFontSize * 1.28,
    h3Threshold: bodyFontSize * 1.12,
    repeatedEdgeSignatures,
  };
}

/**
 * Stage 3: Recursive XY-cut vertical gutter detector for multi-column PDFs (e.g. 2-col papers).
 */
function splitColumnsXY(
  atoms: ProjectedAtom[],
  pageWidth: number,
  depth = 0,
): ProjectedAtom[][] {
  if (atoms.length < 18 || depth >= 2 || pageWidth <= 100) {
    return [atoms];
  }

  const minX = Math.min(...atoms.map((a) => a.x));
  const maxX = Math.max(...atoms.map((a) => a.x + a.width));
  const spanW = maxX - minX;
  if (spanW < pageWidth * 0.55) {
    return [atoms];
  }

  // Build 120-bin horizontal occupancy profile across the inner 25%..75% band
  const bins = 120;
  const occ = new Uint16Array(bins);
  for (const a of atoms) {
    // Ignore wide spanning headers/titles (> 52% of span width) when searching for body gutters
    if (a.width > spanW * 0.52) continue;
    const b0 = Math.max(0, Math.min(bins - 1, Math.floor(((a.x - minX) / spanW) * bins)));
    const b1 = Math.max(
      b0,
      Math.min(bins - 1, Math.floor(((a.x + a.width - minX) / spanW) * bins)),
    );
    for (let b = b0; b <= b1; b++) occ[b] += 1;
  }

  const searchStart = Math.floor(bins * 0.25);
  const searchEnd = Math.ceil(bins * 0.75);
  let bestRunStart = -1;
  let bestRunLen = 0;
  let curStart = -1;
  let curLen = 0;

  for (let b = searchStart; b <= searchEnd; b++) {
    if (occ[b] === 0) {
      if (curStart < 0) curStart = b;
      curLen += 1;
      if (curLen > bestRunLen) {
        bestRunLen = curLen;
        bestRunStart = curStart;
      }
    } else {
      curStart = -1;
      curLen = 0;
    }
  }

  // Require a clear vertical gutter >= 3.5% of span width
  if (bestRunLen < 4 || bestRunStart < 0) {
    return [atoms];
  }

  const gutterCenterX = minX + ((bestRunStart + bestRunLen * 0.5) / bins) * spanW;
  const fullWidthTop: ProjectedAtom[] = [];
  const leftCol: ProjectedAtom[] = [];
  const rightCol: ProjectedAtom[] = [];
  const fullWidthBottom: ProjectedAtom[] = [];

  // Separate spanning full-width titles/captions from column body items
  const colYs = atoms
    .filter((a) => a.width <= spanW * 0.52)
    .map((a) => a.y);
  const colMidY =
    colYs.length > 0
      ? (Math.min(...colYs) + Math.max(...colYs)) * 0.5
      : Number.POSITIVE_INFINITY;

  for (const a of atoms) {
    const spansGutter = a.x < gutterCenterX - 6 && a.x + a.width > gutterCenterX + 6;
    if (spansGutter) {
      if (a.y <= colMidY) fullWidthTop.push(a);
      else fullWidthBottom.push(a);
    } else if (a.x + a.width * 0.5 < gutterCenterX) {
      leftCol.push(a);
    } else {
      rightCol.push(a);
    }
  }

  if (leftCol.length < 6 || rightCol.length < 6) {
    return [atoms];
  }

  const result: ProjectedAtom[][] = [];
  if (fullWidthTop.length > 0) result.push(fullWidthTop);
  result.push(...splitColumnsXY(leftCol, gutterCenterX - minX, depth + 1));
  result.push(...splitColumnsXY(rightCol, maxX - gutterCenterX, depth + 1));
  if (fullWidthBottom.length > 0) result.push(fullWidthBottom);
  return result;
}

/**
 * Stage 4: Clusters atoms inside a single column into sorted horizontal visual lines
 * with adaptive CJK-aware spacing and inline bold/italic formatting.
 */
function buildColumnLines(atoms: ProjectedAtom[]): TextLine[] {
  if (atoms.length === 0) return [];
  const sorted = [...atoms].sort((a, b) => a.y - b.y || a.x - b.x);

  const rawRows: ProjectedAtom[][] = [];
  for (const atom of sorted) {
    const prevRow = rawRows[rawRows.length - 1];
    if (prevRow) {
      const refY = prevRow[0].y;
      const tol = Math.max(prevRow[0].height, atom.height) * 0.48;
      if (Math.abs(atom.y - refY) <= tol) {
        prevRow.push(atom);
        continue;
      }
    }
    rawRows.push([atom]);
  }

  const colLeft = Math.min(...atoms.map((a) => a.x));
  const colRight = Math.max(...atoms.map((a) => a.x + a.width));
  const lines: TextLine[] = [];

  for (const row of rawRows) {
    row.sort((a, b) => a.x - b.x);
    let plain = "";
    let html = "";
    let weightedFont = 0;
    let totalChars = 0;
    let boldChars = 0;
    let italicChars = 0;
    let prevEnd = row[0].x;
    let prevChar = "";

    for (let i = 0; i < row.length; i++) {
      const a = row[i];
      const text = a.str;
      if (i > 0) {
        const gap = a.x - prevEnd;
        const avgCharW = a.fontSize * 0.45;
        const firstCh = text.trimStart().charAt(0);
        const bothCjk = isCjkChar(prevChar) && isCjkChar(firstCh);
        const needsSpace =
          !plain.endsWith(" ") &&
          !text.startsWith(" ") &&
          ((!bothCjk && gap > avgCharW * 0.32) || (bothCjk && gap > a.fontSize * 0.9));
        if (needsSpace) {
          plain += " ";
          html += " ";
        }
      }

      const trimmedLen = text.trim().length;
      if (trimmedLen > 0) {
        weightedFont += a.fontSize * trimmedLen;
        totalChars += trimmedLen;
        if (a.bold) boldChars += trimmedLen;
        if (a.italic) italicChars += trimmedLen;
      }

      let piece = escapeHtml(text);
      if (a.bold && trimmedLen > 0) piece = `<strong>${piece}</strong>`;
      if (a.italic && trimmedLen > 0) piece = `<em>${piece}</em>`;

      plain += text;
      html += piece;
      prevEnd = Math.max(prevEnd, a.x + a.width);
      const lastNonWs = text.trimEnd();
      if (lastNonWs.length > 0) {
        prevChar = lastNonWs.charAt(lastNonWs.length - 1);
      }
    }

    const cleanPlain = plain.replace(/[ \t]+/g, " ").trim();
    if (!cleanPlain) continue;

    const avgFont = totalChars > 0 ? weightedFont / totalChars : row[0].fontSize;
    lines.push({
      x: row[0].x,
      right: Math.max(...row.map((a) => a.x + a.width)),
      y: row[0].y,
      height: Math.max(...row.map((a) => a.height)),
      fontSize: avgFont,
      boldRatio: totalChars > 0 ? boldChars / totalChars : 0,
      italicRatio: totalChars > 0 ? italicChars / totalChars : 0,
      text: cleanPlain,
      html: html.trim(),
      colLeft,
      colRight,
    });
  }
  return lines;
}

function classifyHeadingLevel(
  line: TextLine,
  profile: PdfReflowDocumentProfile,
): 1 | 2 | 3 | null {
  if (line.text.length > 140) return null;
  if (line.fontSize >= profile.h1Threshold) return 1;
  if (line.fontSize >= profile.h2Threshold) return 2;
  if (line.fontSize >= profile.h3Threshold && line.boldRatio >= 0.6) return 3;
  if (
    line.boldRatio >= 0.85 &&
    line.text.length <= 72 &&
    !/[.,;?!。，；？！]$/.test(line.text) &&
    line.fontSize >= profile.bodyFontSize * 0.98
  ) {
    return 3;
  }
  return null;
}

function detectListPrefix(text: string): { kind: "ul" | "ol"; restOffset: number } | null {
  const ulMatch = text.match(/^([•●▪◦‣–—*-])\s+/);
  if (ulMatch) {
    return { kind: "ul", restOffset: ulMatch[0].length };
  }
  const olMatch = text.match(/^(\d{1,3}[.)]|\([a-z0-9]{1,3}\)|[a-z][.)])\s+/i);
  if (olMatch) {
    return { kind: "ol", restOffset: olMatch[0].length };
  }
  return null;
}

function joinWithDeHyphenation(prevHtml: string, prevPlain: string, nextHtml: string, nextPlain: string): { html: string; plain: string } {
  const endsSoftHyphen =
    /[a-zA-Z]-$/.test(prevPlain) && /^[a-z]/.test(nextPlain);
  if (endsSoftHyphen) {
    const trimmedPrevHtml = prevHtml.replace(/-(<\/(?:strong|em)>)*$/, "$1");
    return {
      html: `${trimmedPrevHtml}${nextHtml}`,
      plain: `${prevPlain.slice(0, -1)}${nextPlain}`,
    };
  }
  const lastCh = prevPlain.charAt(prevPlain.length - 1);
  const firstCh = nextPlain.charAt(0);
  const joiner = isCjkChar(lastCh) && isCjkChar(firstCh) ? "" : " ";
  return {
    html: `${prevHtml}${joiner}${nextHtml}`,
    plain: `${prevPlain}${joiner}${nextPlain}`,
  };
}

/**
 * Stage 5: Synthesizes semantic HTML blocks (`<h1>`-`<h3>`, `<p>`, `<ul>`, `<ol>`) from visual lines.
 */
function synthesizeLinesToHtml(
  lines: TextLine[],
  profile: PdfReflowDocumentProfile,
): { html: string; plain: string } {
  if (lines.length === 0) return { html: "", plain: "" };

  // Median inter-line gap for paragraph break threshold
  const gaps: number[] = [];
  for (let i = 1; i < lines.length; i++) {
    const g = lines[i].y - (lines[i - 1].y + lines[i - 1].height);
    if (g >= -4 && g < lines[i].height * 4) gaps.push(g);
  }
  gaps.sort((a, b) => a - b);
  const medianGap = gaps.length > 0 ? gaps[Math.floor(gaps.length / 2)] : 4;
  const paraGapThreshold = Math.max(medianGap * 1.45, profile.bodyFontSize * 0.65);

  const blocks: string[] = [];
  const plainParts: string[] = [];

  let curHtml = "";
  let curPlain = "";
  let curKind: "p" | "h1" | "h2" | "h3" | "ul" | "ol" = "p";
  let listItems: string[] = [];
  let listTag: "ul" | "ol" | null = null;

  const flushList = () => {
    if (listTag && listItems.length > 0) {
      blocks.push(
        `<${listTag}>${listItems.map((it) => `<li>${it}</li>`).join("")}</${listTag}>`,
      );
    }
    listItems = [];
    listTag = null;
  };

  const flushBlock = () => {
    if (!curPlain.trim()) {
      curHtml = "";
      curPlain = "";
      return;
    }
    if (curKind === "ul" || curKind === "ol") {
      if (listTag && listTag !== curKind) flushList();
      listTag = curKind;
      listItems.push(curHtml);
    } else {
      flushList();
      blocks.push(`<${curKind}>${curHtml}</${curKind}>`);
    }
    plainParts.push(curPlain.trim());
    curHtml = "";
    curPlain = "";
    curKind = "p";
  };

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const heading = classifyHeadingLevel(line, profile);
    const listMatch = heading ? null : detectListPrefix(line.text);

    if (heading) {
      const hTag = heading === 1 ? "h1" : heading === 2 ? "h2" : "h3";
      if (curPlain && curKind === hTag && i > 0) {
        const gap = line.y - (lines[i - 1].y + lines[i - 1].height);
        if (gap <= line.height * 0.9) {
          const joined = joinWithDeHyphenation(curHtml, curPlain, line.html, line.text);
          curHtml = joined.html;
          curPlain = joined.plain;
          continue;
        }
      }
      flushBlock();
      curKind = hTag;
      curHtml = line.html;
      curPlain = line.text;
      continue;
    }

    if (listMatch) {
      flushBlock();
      curKind = listMatch.kind;
      const strippedPlain = line.text.slice(listMatch.restOffset).trim();
      curHtml = escapeHtml(strippedPlain);
      curPlain = strippedPlain;
      continue;
    }

    // Decide whether this body line continues the previous paragraph or starts a new one
    if (curPlain && i > 0) {
      const prev = lines[i - 1];
      const gap = line.y - (prev.y + prev.height);
      const colWidth = Math.max(line.colRight - line.colLeft, 120);
      const firstLineIndent = line.x - line.colLeft;
      const prevFillRatio = (prev.right - prev.colLeft) / colWidth;
      const prevTerminal = /[.?!。？！:：»"”')]$/.test(prev.text);

      const shouldBreak =
        curKind === "h1" ||
        curKind === "h2" ||
        curKind === "h3" ||
        gap > paraGapThreshold ||
        firstLineIndent > line.fontSize * 1.15 ||
        (prevFillRatio < 0.8 && prevTerminal);

      if (shouldBreak) {
        flushBlock();
        curKind = "p";
        curHtml = line.html;
        curPlain = line.text;
      } else {
        const joined = joinWithDeHyphenation(curHtml, curPlain, line.html, line.text);
        curHtml = joined.html;
        curPlain = joined.plain;
      }
    } else {
      curKind = "p";
      curHtml = line.html;
      curPlain = line.text;
    }
  }

  flushBlock();
  flushList();

  return {
    html: blocks.join("\n"),
    plain: plainParts.join("\n\n"),
  };
}

/** Converts a cached offline `OcrPageResult` into clean reflowable HTML paragraphs. */
export function buildReflowHtmlFromOcr(ocr: OcrPageResult): {
  html: string;
  plain: string;
} {
  const raw = ocr.plainText.trim();
  if (!raw) return { html: "", plain: "" };
  const paragraphs = raw
    .split(/\n{2,}/)
    .map((p) => p.replace(/\n/g, " ").replace(/\s+/g, " ").trim())
    .filter(Boolean);
  const html =
    paragraphs.length > 0
      ? paragraphs.map((p) => `<p>${escapeHtml(p)}</p>`).join("\n")
      : `<p>${escapeHtml(raw)}</p>`;
  return { html, plain: paragraphs.join("\n\n") || raw };
}

/**
 * Extracts and reflows a single PDF page (`pageIndex`: 0-based) into clean semantic HTML.
 * Automatically strips running headers/footers, handles rotated & multi-column layouts,
 * detects scanned pages, and uses cached offline OCR text when available.
 */
export async function reflowPdfPage(
  doc: pdfjsLib.PDFDocumentProxy,
  pageIndex: number,
  profile: PdfReflowDocumentProfile,
  cachedOcr?: OcrPageResult | null,
): Promise<PdfReflowPageResult> {
  const page = await doc.getPage(pageIndex + 1);
  const viewport = page.getViewport({ scale: 1 });
  const textContent = await page.getTextContent();

  const allAtoms = extractPageAtoms(
    textContent.items as RawTextItem[],
    (textContent.styles ?? {}) as Record<string, RawTextStyle>,
    viewport,
  );

  // Strip running headers/footers & standalone page numbers in top/bottom 9% margin
  const filteredAtoms = allAtoms.filter((atom) => {
    const trimmed = atom.str.trim();
    if (!trimmed) return false;
    const relY = atom.y / Math.max(viewport.height, 1);
    if (relY < 0.09 || relY > 0.91) {
      if (isStandalonePageNumber(trimmed)) return false;
      const sig = normalizeEdgeSignature(trimmed);
      if (profile.repeatedEdgeSignatures.has(sig)) return false;
    }
    return true;
  });

  const nonWsChars = filteredAtoms.reduce(
    (sum, a) => sum + a.str.replace(/\s+/g, "").length,
    0,
  );
  const isScannedLikely = nonWsChars < 24;

  if (isScannedLikely && cachedOcr && cachedOcr.plainText.trim().length > 0) {
    const fromOcr = buildReflowHtmlFromOcr(cachedOcr);
    return {
      pageIndex,
      html: fromOcr.html,
      plainText: fromOcr.plain,
      charCount: fromOcr.plain.length,
      isScannedLikely: true,
      usedOcr: true,
    };
  }

  const columns = splitColumnsXY(filteredAtoms, viewport.width);
  const htmlChunks: string[] = [];
  const plainChunks: string[] = [];

  for (const colAtoms of columns) {
    const lines = buildColumnLines(colAtoms);
    const { html, plain } = synthesizeLinesToHtml(lines, profile);
    if (html) htmlChunks.push(html);
    if (plain) plainChunks.push(plain);
  }

  const combinedHtml = htmlChunks.join("\n");
  const combinedPlain = plainChunks.join("\n\n");

  return {
    pageIndex,
    html: combinedHtml,
    plainText: combinedPlain,
    charCount: combinedPlain.replace(/\s+/g, "").length,
    isScannedLikely,
    usedOcr: false,
  };
}
