/**
 * Spatial 6-Stage PDF Reflow Engine (Multi-Column XY-Cut, Running Header/Footer Stripper,
 * Character-Weighted Typography Classifier, Smart De-Hyphenation & Offline OCR Fallback).
 *
 * Produces clean semantic HTML (`<h1>`–`<h3>`, `<p>`, `<ul>`, `<ol>`, `<strong>`, `<em>`)
 * that flows directly inside yomiri's Reflowable Reader stage so users enjoy full Quiet Ivory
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
  needsRecognition: boolean;
}

export interface ProjectedAtom {
  figure?: { data: string; label: string; width: number; height: number };
  str: string;
  x: number;
  y: number; // top-down viewport Y (baseline/top)
  width: number;
  height: number;
  fontSize: number;
  bold: boolean;
  italic: boolean;
  rtl: boolean;
  spaceAfter?: boolean;
  vertical?: boolean;
  table?: TableCell[][];
  equation?: EquationPart[];
  fraction?: [string, string];
}

export interface TableCell {
  value: string;
  rows: number;
  cols: number;
}
export interface EquationPart {
  text: string;
  script?: "sup" | "sub";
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
  dir?: string;
}

interface RawTextStyle {
  fontFamily?: string;
}

export function escapeHtml(text: string): string {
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
  return text.replace(/\d+/g, "#").replace(/\s+/g, " ").trim().toLowerCase();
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

// Work in the dominant baseline's coordinate system. /Rotate alone must
// not turn horizontal lines into columns. Some scans already rotate the text matrix.
function extractPageAtoms(
  items: RawTextItem[],
  styles: Record<string, RawTextStyle>,
  viewport: pdfjsLib.PageViewport,
) {
  const weights = [0, 0, 0, 0];
  for (const { transform: tr, str } of items) {
    if (!tr || !str?.trim()) continue;
    if (!Number.isFinite(tr[0]) || !Number.isFinite(tr[1])) continue;
    const quadrant =
      (Math.round((Math.atan2(tr[1], tr[0]) * 2) / Math.PI) + 4) % 4;
    weights[quadrant] += str.length;
  }
  const angle = weights.some(Boolean)
    ? weights.indexOf(Math.max(...weights)) * 90
    : (viewport.rotation ?? 0);
  const vp =
    (viewport.rotation ?? 0) === angle
      ? viewport
      : viewport.clone({ rotation: angle });
  const atoms: ProjectedAtom[] = [];
  const seen = new Set<string>();
  for (const item of items) {
    const tr = item.transform;
    const raw = (item.str ?? "").replace(
      /[\u0000-\u0008\u000b-\u001f\u200b\ufeff]/g,
      "",
    );
    const str = raw.trim();
    if (!str) {
      if (raw && atoms.length) atoms[atoms.length - 1].spaceAfter = true;
      continue;
    }
    if (!tr || tr.length < 6 || !tr.every(Number.isFinite)) continue;
    const [x, baseline] = vp.convertToViewportPoint(tr[4], tr[5]);
    const scale = vp.userUnit || 1;
    const vertical = item.dir === "ttb";
    // PDF.js reports the advance on the vertical axis for true vertical fonts.
    const height =
      (Math.abs((vertical ? item.width : item.height) ?? 0) ||
        Math.hypot(tr[2], tr[3]) ||
        Math.hypot(tr[0], tr[1]) ||
        12) * scale;
    const width =
      Math.abs((vertical ? item.height : item.width) ?? 0) * scale ||
      str.length * height * (vertical ? 1 : 0.4);
    if (![x, baseline, height, width].every(Number.isFinite)) continue;
    const key = [Math.round(x), Math.round(baseline), str].join(":");
    if (seen.has(key)) continue; // overprinted glyphs and duplicate hidden layers
    seen.add(key);
    const font =
      (item.fontName ?? "") +
      " " +
      (styles[item.fontName ?? ""]?.fontFamily ?? "");
    if (/^\s/.test(raw) && atoms.length)
      atoms[atoms.length - 1].spaceAfter = true;
    atoms.push({
      str,
      x,
      y: baseline - height * 0.85,
      width: vertical ? height : width,
      height: vertical ? width : height,
      vertical,
      fontSize: height,
      bold: /bold|black|heavy|demi/i.test(font),
      italic: /italic|oblique|slant/i.test(font),
      rtl: item.dir === "rtl",
      spaceAfter: /\s$/.test(raw),
    });
  }
  return {
    atoms,
    width: vp.width,
    height: vp.height,
    rotation: vp.rotation ?? 0,
  };
}

export function visualRows(atoms: ProjectedAtom[]) {
  const rows: ProjectedAtom[][] = [];
  for (const atom of [...atoms].sort((a, b) => a.y - b.y || a.x - b.x)) {
    const row = rows.at(-1);
    if (
      row &&
      Math.abs(atom.y - row[0].y) <= Math.max(row[0].height, atom.height) * 0.48
    )
      row.push(atom);
    else rows.push([atom]);
  }
  for (const row of rows) row.sort((a, b) => a.x - b.x);
  return rows;
}

// Compare complete marginal lines, never common individual words such as "the".
function edgeKey(row: ProjectedAtom[], height: number) {
  if (row.some((a) => a.vertical)) return null;
  const rel = row[0].y / Math.max(height, 1);
  if (rel >= 0.09 && rel <= 0.91) return null;
  const text = row.map((a) => a.str).join(" ");
  if (text.length > 100) return null;
  return (rel < 0.09 ? "top:" : "bottom:") + normalizeEdgeSignature(text);
}

/**
 * Stage 1: Samples up to 12 pages across the PDF to establish the true character-weighted
 * body font size and detect recurring running headers / footers.
 */
const profiles = new WeakMap<
  pdfjsLib.PDFDocumentProxy,
  Promise<PdfReflowDocumentProfile>
>();
export function analyzePdfDocumentProfile(doc: pdfjsLib.PDFDocumentProxy) {
  let profile = profiles.get(doc);
  if (!profile) {
    profile = sampleProfile(doc);
    profiles.set(doc, profile);
  }
  return profile;
}

async function sampleProfile(
  doc: pdfjsLib.PDFDocumentProxy,
): Promise<PdfReflowDocumentProfile> {
  const numPages = doc.numPages;
  const sampleCount = Math.min(numPages, 12);
  const samplePages = new Set<number>();
  for (let i = 0; i < sampleCount; i++) {
    const p = Math.min(
      numPages,
      Math.max(
        1,
        Math.round(
          1 + (i * Math.max(0, numPages - 1)) / Math.max(1, sampleCount - 1),
        ),
      ),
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
      const { atoms, height } = extractPageAtoms(
        tc.items as RawTextItem[],
        (tc.styles ?? {}) as Record<string, RawTextStyle>,
        vp,
      );

      const seenOnThisPage = new Set<string>();
      for (const atom of atoms) {
        const trimmed = atom.str.trim();
        if (!trimmed) continue;
        const bucket = Math.round(atom.fontSize * 2) / 2;
        fontHistogram.set(
          bucket,
          (fontHistogram.get(bucket) ?? 0) + trimmed.length,
        );
      }
      for (const row of visualRows(atoms)) {
        const sig = edgeKey(row, height);
        if (sig && row.every((a) => a.fontSize <= 16)) seenOnThisPage.add(sig);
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
  if (atoms.length < 4 || depth >= 3) return [atoms];
  const rows = visualRows(atoms);
  let min = Infinity,
    max = -Infinity;
  for (const atom of atoms) {
    min = Math.min(min, atom.x);
    max = Math.max(max, atom.x + atom.width);
  }
  const span = max - min;
  if (span < pageWidth * 0.35 || span <= 0) return [atoms];

  // Vote for persistent horizontal whitespace between aligned runs. A long
  // line spanning the gutter separates sections instead of invalidating it.
  const votes = new Uint32Array(120);
  for (const row of rows) {
    let right = min;
    for (const a of row) {
      if (
        right > min &&
        a.x - right >= Math.max(a.fontSize * 1.35, span * 0.026)
      ) {
        for (
          let i = Math.ceil(((right - min) / span) * 120);
          i < ((a.x - min) / span) * 120;
          i++
        )
          votes[i]++;
      }
      right = Math.max(right, a.x + a.width);
    }
  }
  let best = 0;
  for (let i = 25; i < 96; i++) {
    if (
      votes[i] > votes[best] ||
      (votes[i] === votes[best] && Math.abs(i - 60) < Math.abs(best - 60))
    )
      best = i;
  }
  if (votes[best] < 2) {
    // Staggered baselines may never share a row. Look for an empty vertical
    // strip with overlapping text blocks on both sides.
    const occupied = new Uint8Array(120);
    for (const a of atoms) {
      if (a.width > span * 0.55) continue;
      occupied.fill(
        1,
        Math.floor(((a.x - min) / span) * 120),
        Math.ceil(((a.x + a.width - min) / span) * 120),
      );
    }
    let longest = 3;
    best = 0;
    for (let i = 25; i < 96; i++) {
      if (occupied[i]) continue;
      const start = i;
      while (i < 96 && !occupied[i]) i++;
      if (i - start > longest) {
        longest = i - start;
        best = (i + start) / 2;
      }
    }
    if (!best) return [atoms];
  }
  const cut = min + (span * best) / 120;
  const result: ProjectedAtom[][] = [];
  let left: ProjectedAtom[] = [],
    right: ProjectedAtom[] = [],
    spanning: ProjectedAtom[] = [];
  let split = false;
  const flush = () => {
    if (!left.length && !right.length) return;
    if (
      left.length >= 2 &&
      right.length >= 2 &&
      Math.min(left.at(-1)!.y, right.at(-1)!.y) >
        Math.max(left[0].y, right[0].y)
    ) {
      const rtl = dominantRtl([...left, ...right]);
      const a = splitColumnsXY(left, cut - min, depth + 1);
      const b = splitColumnsXY(right, max - cut, depth + 1);
      result.push(...(rtl ? b : a), ...(rtl ? a : b));
      split = true;
    } else result.push([...left, ...right]);
    left = [];
    right = [];
  };
  for (const row of rows) {
    const l = row.filter((a) => a.x < cut);
    const r = row.slice(l.length);
    const last = l.at(-1);
    if (
      last &&
      (last.x + last.width > cut ||
        (r.length && r[0].x - last.x - last.width < last.height))
    ) {
      flush();
      for (const atom of row) spanning.push(atom);
    } else {
      if (spanning.length) {
        result.push(spanning);
        spanning = [];
      }
      for (const atom of l) left.push(atom);
      for (const atom of r) right.push(atom);
    }
  }
  flush();
  if (spanning.length) result.push(spanning);
  return split ? result : [atoms];
}

/**
 * Stage 4: Clusters atoms inside a single column into sorted horizontal visual lines
 * with adaptive CJK-aware spacing and inline bold/italic formatting.
 */
function dominantRtl(atoms: ProjectedAtom[]) {
  let weight = 0;
  for (const atom of atoms) {
    const letters = atom.str.match(/\p{L}/gu)?.length ?? 0;
    weight += atom.rtl ? letters : -letters;
  }
  return weight > 0;
}

function buildColumnLines(atoms: ProjectedAtom[]): TextLine[] {
  if (atoms.length === 0) return [];
  const rawRows = visualRows(atoms);
  let colLeft = Infinity,
    colRight = -Infinity;
  for (const a of atoms) {
    colLeft = Math.min(colLeft, a.x);
    colRight = Math.max(colRight, a.x + a.width);
  }
  const lines: TextLine[] = [];

  for (const row of rawRows) {
    const x = row[0].x;
    const right = row.reduce((max, a) => Math.max(max, a.x + a.width), x);
    const rtl = dominantRtl(row);
    // Strings from PDF.js are already logical. Reverse the order of runs,
    // preserving LTR numbers, units and names within an RTL line (and vice versa).
    if (rtl) row.reverse();
    for (let first = 0; first < row.length; ) {
      if (row[first].rtl === rtl) {
        first++;
        continue;
      }
      let end = first + 1;
      while (end < row.length && row[end].rtl !== rtl) end++;
      for (let i = first, j = end - 1; i < j; i++, j--)
        [row[i], row[j]] = [row[j], row[i]];
      first = end;
    }
    let plain = "";
    let html = "";
    let weightedFont = 0;
    let totalChars = 0;
    let boldChars = 0;
    let italicChars = 0;
    let prevChar = "";

    for (let i = 0; i < row.length; i++) {
      const a = row[i];
      const text = a.str;
      if (i > 0) {
        const previous = row[i - 1];
        const gap = Math.max(
          previous.x - a.x - a.width,
          a.x - previous.x - previous.width,
        );
        const avgCharW = a.fontSize * 0.45;
        const firstCh = text.trimStart().charAt(0);
        const bothCjk = isCjkChar(prevChar) && isCjkChar(firstCh);
        const needsSpace =
          !plain.endsWith(" ") &&
          !text.startsWith(" ") &&
          (previous.spaceAfter ||
            previous.rtl !== a.rtl ||
            (!bothCjk && gap > avgCharW * 0.32) ||
            (bothCjk && gap > a.fontSize * 0.9));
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
      const lastNonWs = text.trimEnd();
      if (lastNonWs.length > 0) {
        prevChar = lastNonWs.charAt(lastNonWs.length - 1);
      }
    }

    const cleanPlain = plain.replace(/[ \t]+/g, " ").trim();
    if (!cleanPlain) continue;

    const avgFont =
      totalChars > 0 ? weightedFont / totalChars : row[0].fontSize;
    lines.push({
      x,
      right,
      y: row[0].y,
      height: row.reduce((max, a) => Math.max(max, a.height), 0),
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

function detectListPrefix(
  text: string,
): { kind: "ul" | "ol"; restOffset: number } | null {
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

function joinWithDeHyphenation(
  prevHtml: string,
  prevPlain: string,
  nextHtml: string,
  nextPlain: string,
): { html: string; plain: string } {
  const endsSoftHyphen =
    /\p{L}[-\u00ad]$/u.test(prevPlain) && /^\p{Ll}/u.test(nextPlain);
  if (endsSoftHyphen) {
    const trimmedPrevHtml = prevHtml.replace(
      /[-\u00ad]((?:<\/(?:strong|em)>)*)$/,
      "$1",
    );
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
  const paraGapThreshold = Math.max(
    medianGap * 1.45,
    profile.bodyFontSize * 0.65,
  );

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
          const joined = joinWithDeHyphenation(
            curHtml,
            curPlain,
            line.html,
            line.text,
          );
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
        (curKind === "p" &&
          firstLineIndent > line.fontSize * 1.15 &&
          line.x - prev.x > line.fontSize * 0.8) ||
        ((curKind === "ul" || curKind === "ol") &&
          firstLineIndent < line.fontSize * 0.5 &&
          prevTerminal) ||
        (prevFillRatio < 0.8 && prevTerminal);

      if (shouldBreak) {
        flushBlock();
        curKind = "p";
        curHtml = line.html;
        curPlain = line.text;
      } else {
        const joined = joinWithDeHyphenation(
          curHtml,
          curPlain,
          line.html,
          line.text,
        );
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

// Preserve numeric tables row by row. A normal newspaper column must not
// become a table merely because adjacent lines happen to share a baseline.
function tableCells(row: ProjectedAtom[]) {
  const cells: ProjectedAtom[][] = [];
  for (const atom of row) {
    const last = cells.at(-1)?.at(-1);
    if (!last || atom.x - last.x - last.width > atom.fontSize * 1.5)
      cells.push([]);
    cells[cells.length - 1].push(atom);
  }
  return cells;
}
// Cluster explicit vertical font runs by their baseline, then order adjacent
// columns from the right. Do not rotate horizontal text on the same page.
function verticalColumns(atoms: ProjectedAtom[]) {
  if (!atoms.some((a) => a.vertical)) return atoms;
  const remaining = atoms.filter((a) => !a.vertical);
  const ordered = atoms
    .filter((a) => a.vertical)
    .sort((a, b) => b.x - a.x || a.y - b.y);
  const columns: ProjectedAtom[][] = [];
  for (const a of ordered) {
    const col = columns.at(-1);
    if (
      col &&
      Math.abs(col[0].x - a.x) < Math.min(col[0].width, a.width) * 0.48
    )
      col.push(a);
    else columns.push([a]);
  }
  let group: ProjectedAtom | undefined;
  let lastLeft = Infinity;
  for (const col of columns) {
    col.sort((a, b) => a.y - b.y);
    const first = col[0];
    const top = first.y;
    const bottom = col.reduce((v, a) => Math.max(v, a.y + a.height), top);
    const text = col.map((a) => a.str).join("");
    if (
      group &&
      lastLeft - first.x < first.width * 4 &&
      top < group.y + group.height &&
      bottom > group.y
    ) {
      const maxY = Math.max(group.y + group.height, bottom);
      group.y = Math.min(group.y, top);
      group.height = maxY - group.y;
      group.width += lastLeft - first.x;
      group.x = first.x;
      group.str += text;
    } else {
      group = { ...first, str: text, height: bottom - top };
      remaining.push(group);
    }
    lastLeft = first.x;
  }
  // Treat each assembled block as a single anchor for row grouping.
  for (const atom of remaining) if (atom.vertical) atom.height = 1;
  return remaining;
}

// Only infer blank slots if the remaining cells line up unambiguously.
// An unruled gap alone never implies a merged cell.
function alignCells(row: ProjectedAtom[][], header: ProjectedAtom[][]) {
  if (row.length > header.length || row.length < 2) return null;
  const aligned: ProjectedAtom[][] = Array.from(
    { length: header.length },
    () => [],
  );
  let next = 0;
  for (const cell of row) {
    const first = cell[0];
    const fits = header
      .map(([target], k) =>
        k >= next &&
        Math.abs(first.x - target.x) <
          Math.min(first.fontSize, target.fontSize) * 2.5
          ? k
          : -1,
      )
      .filter((i) => i >= 0);
    if (fits.length !== 1) return null;
    aligned[fits[0]] = cell;
    next = fits[0] + 1;
  }
  return aligned;
}

function tableBlock(rows: TableCell[][]) {
  return {
    html:
      '<div class="hr-pdf-table" tabindex="0"><table><tbody>' +
      rows
        .map(
          (row) =>
            "<tr>" +
            row
              .map(
                (c) =>
                  "<td" +
                  (c.rows > 1 ? ' rowspan="' + c.rows + '"' : "") +
                  (c.cols > 1 ? ' colspan="' + c.cols + '"' : "") +
                  ">" +
                  escapeHtml(c.value) +
                  "</td>",
              )
              .join("") +
            "</tr>",
        )
        .join("") +
      "</tbody></table></div>",
    plain: rows.map((row) => row.map((c) => c.value).join("\t")).join("\n"),
  };
}

export function reconstruct(
  atoms: ProjectedAtom[],
  width: number,
  profile: PdfReflowDocumentProfile,
) {
  const blocks: { html: string; plain: string }[] = [];
  const rows = visualRows(verticalColumns(atoms));
  const cells = rows.map(tableCells);
  let start = 0;
  const proseUntil = (end: number) => {
    if (end <= start) return;
    for (const col of splitColumnsXY(rows.slice(start, end).flat(), width)) {
      let prose: ProjectedAtom[] = [];
      const flush = () => {
        if (prose.length)
          blocks.push(synthesizeLinesToHtml(buildColumnLines(prose), profile));
        prose = [];
      };
      for (const atom of col) {
        if (atom.table) {
          flush();
          blocks.push(tableBlock(atom.table));
          continue;
        }
        if (atom.vertical) {
          flush();
          blocks.push({
            html: "<p>" + escapeHtml(atom.str) + "</p>",
            plain: atom.str,
          });
          continue;
        }
        const image = atom.figure;
        if (!image) {
          prose.push(atom);
          continue;
        }
        flush();
        const caption = atom.str
          ? '<figcaption class="hr-pdf-equation">' +
            (atom.fraction
              ? "<math><mfrac><mtext>" +
                escapeHtml(atom.fraction[0]) +
                "</mtext><mtext>" +
                escapeHtml(atom.fraction[1]) +
                "</mtext></mfrac></math>"
              : (atom.equation
                  ?.map((p) =>
                    p.script === "sup" || p.script === "sub"
                      ? "<" +
                        p.script +
                        ">" +
                        escapeHtml(p.text) +
                        "</" +
                        p.script +
                        ">"
                      : escapeHtml(p.text),
                  )
                  .join("") ?? escapeHtml(atom.str))) +
            "</figcaption>"
          : "";
        blocks.push({
          html:
            '<figure class="hr-pdf-figure"><img alt="' +
            escapeHtml(image.label) +
            '" src="' +
            escapeHtml(image.data) +
            '" width="' +
            image.width +
            '" height="' +
            image.height +
            '">' +
            caption +
            "</figure>",
          plain: atom.str,
        });
      }
      flush();
    }
  };
  for (let i = 0; i < cells.length; ) {
    const header = cells[i];
    if (
      header.length < 2 ||
      header.length > 8 ||
      rows[i].some((a) => a.figure || a.table || a.vertical)
    ) {
      i++;
      continue;
    }
    let end = i + 1;
    let numericRows = 0,
      fullRows = 0;
    const aligned = [header];
    while (
      end < cells.length &&
      !rows[end].some((a) => a.figure || a.table || a.vertical) &&
      rows[end][0].y - rows[end - 1][0].y < rows[end][0].height * 3
    ) {
      const row = alignCells(cells[end], header);
      if (!row) break;
      const populated = cells[end].length;
      const numbers = row.filter((cell) =>
        /^[+\-−(]?\d[\d.,:%/)\s−–-]*$/u.test(cell.map((a) => a.str).join("")),
      ).length;
      if (numbers >= Math.min(2, populated - 1)) numericRows++;
      if (populated === header.length) fullRows++;
      aligned.push(row);
      end++;
    }
    if (numericRows < 2 || numericRows < (end - i - 1) * 0.7 || fullRows < 1) {
      i = end;
      continue;
    }
    proseUntil(i);
    blocks.push(
      tableBlock(
        aligned.map((row) =>
          row.map((cell) => ({
            rows: 1,
            cols: 1,
            value: cell.map((a) => a.str).join(" "),
          })),
        ),
      ),
    );
    i = end;
    start = end;
  }
  proseUntil(rows.length);
  return {
    html: blocks
      .map((b) => b.html)
      .filter(Boolean)
      .join("\n"),
    plain: blocks
      .map((b) => b.plain)
      .filter(Boolean)
      .join("\n\n"),
  };
}

export function validLineBox({
  x,
  y,
  w,
  h,
}: {
  x: number;
  y: number;
  w: number;
  h: number;
}) {
  return (
    [x, y, w, h].every(Number.isFinite) &&
    x >= 0 &&
    y >= 0 &&
    w > 0 &&
    h > 0 &&
    x + w <= 1.01 &&
    y + h <= 1.01
  );
}

/** Converts a cached offline `OcrPageResult` into clean reflowable HTML paragraphs. */
export function buildReflowHtmlFromOcr(ocr: OcrPageResult): {
  html: string;
  plain: string;
} {
  const raw = ocr.plainText.trim();
  const valid = (ocr.lines ?? []).filter(
    (l) => l.text.trim() && validLineBox(l),
  );
  if (
    valid.length >= 2 &&
    valid.length === ocr.lines.length &&
    Number.isFinite(ocr.width) &&
    Number.isFinite(ocr.height) &&
    ocr.width > 0 &&
    ocr.height > 0
  ) {
    const atoms = valid.map((l) => ({
      str: l.text.trim(),
      x: l.x * ocr.width,
      y: l.y * ocr.height,
      width: l.w * ocr.width,
      height: l.h * ocr.height,
      fontSize: l.h * ocr.height,
      bold: false,
      italic: false,
      rtl: /^[\u0590-\u08ff]/u.test(l.text),
    }));
    const heights = atoms.map((a) => a.height).sort((a, b) => a - b);
    const bodyFontSize = heights[Math.floor(heights.length / 2)];
    return reconstruct(atoms, ocr.width, {
      bodyFontSize,
      h1Threshold: bodyFontSize * 1.75,
      h2Threshold: bodyFontSize * 1.45,
      h3Threshold: bodyFontSize * 1.2,
      repeatedEdgeSignatures: new Set(),
    });
  }
  if (!raw) return { html: "", plain: "" };
  const paragraphs = raw
    .replace(/\r\n?/g, "\n")
    .replace(/(\p{L})[-\u00ad]\n(?=\p{Ll})/gu, "$1")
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
  source: "auto" | "image" | "digital" = "auto",
): Promise<PdfReflowPageResult> {
  const { digital } = await readPdfLayout(doc, pageIndex, profile);
  return cachedOcr ? selectPdfText(digital, cachedOcr, source) : digital;
}

export async function readPdfLayout(
  doc: pdfjsLib.PDFDocumentProxy,
  pageIndex: number,
  profile: PdfReflowDocumentProfile,
) {
  const atoms: ProjectedAtom[] = [];
  let width = 1;
  let height = 1;
  let rotation = 0;
  try {
    const page = await doc.getPage(pageIndex + 1);
    const viewport = page.getViewport({ scale: 1 });
    width = viewport.width;
    height = viewport.height;
    rotation = viewport.rotation ?? 0;
    const content = await page.getTextContent();
    const projected = extractPageAtoms(
      content.items as RawTextItem[],
      content.styles,
      viewport,
    );
    width = projected.width;
    height = projected.height;
    rotation = projected.rotation;
    for (const row of visualRows(projected.atoms)) {
      const sig = edgeKey(row, projected.height);
      if (
        sig &&
        (profile.repeatedEdgeSignatures.has(sig) ||
          isStandalonePageNumber(row.map((a) => a.str).join(" ")))
      )
        continue;
      for (const atom of row) atoms.push(atom);
    }
  } catch {
    // A broken text stream can still render to an image or have a saved scan.
  }
  const text = atoms
    .map((a) => a.str)
    .join("")
    .replace(/\s/g, "");
  const bad = text.match(/[\uFFFD\p{Co}]|\(cid:\d+\)/gu)?.length ?? 0;
  const broken =
    bad >= Math.max(2, text.length * 0.06) ||
    (text.length > 12 && !/[\p{L}\p{N}]/u.test(text));
  const isScannedLikely =
    broken ||
    text.length === 0 ||
    (text.length < 24 &&
      (atoms.length === 0 ||
        atoms.every((a) => a.fontSize < profile.h2Threshold)));
  const { html, plain } = reconstruct(atoms, width, profile);
  const digital = {
    pageIndex,
    html,
    plainText: plain,
    charCount: plain.replace(/\s/g, "").length,
    isScannedLikely,
    usedOcr: false,
    needsRecognition: broken || !plain.trim(),
  };
  return { atoms, width, height, rotation, digital };
}

export type PdfLayout = Awaited<ReturnType<typeof readPdfLayout>>;

/** Keep native text unless the scan recovers substantially more content or the reader chooses it. */
export function selectPdfText(
  digital: PdfReflowPageResult,
  scan: OcrPageResult,
  source: "auto" | "digital" | "image",
) {
  if (source === "digital" || !scan.plainText.trim()) return digital;
  if (
    source === "auto" &&
    digital.charCount > 0 &&
    !usableRecognition(scan.plainText)
  )
    return digital;
  const count = scan.plainText.replace(/\s/g, "").length;
  if (
    source === "auto" &&
    !digital.needsRecognition &&
    count <= digital.charCount * (digital.isScannedLikely ? 1 : 1.75)
  )
    return digital;
  const { html, plain } = buildReflowHtmlFromOcr(scan);
  return {
    ...digital,
    html,
    plainText: plain,
    charCount: plain.replace(/\s/g, "").length,
    usedOcr: true,
    needsRecognition: false,
  };
}

// A long string of replacement glyphs or repeated noise is not evidence of more content.
export function usableRecognition(input: string) {
  const text = input.replace(/\s/gu, "");
  if (!text || /(.)\1{9,}/u.test(text)) return false;
  const invalid = text.match(/[\uFFFD\p{Co}\p{Cc}]|\(cid:\d+\)/gu)?.length ?? 0;
  return (
    invalid * 25 < text.length &&
    (text.match(/[\p{L}\p{N}]/gu)?.length ?? 0) >= text.length * 0.45
  );
}
