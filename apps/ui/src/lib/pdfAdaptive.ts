import type { Grid, Rule } from "./pdfGrid.ts";
/** Spatial composition for one physical PDF page. No filesystem or network access. */
import {
  escapeHtml,
  validLineBox,
  type EquationPart,
  reconstruct,
  usableRecognition,
  visualRows,
  type PdfLayout,
  type PdfReflowDocumentProfile,
  type ProjectedAtom,
} from "./pdfReflowEngine.ts";
import type { OcrPageResult } from "./tauri";

export interface Region {
  parts?: ProjectedAtom[];
  fraction?: [string, string];
  complexFormula?: boolean;
  rules?: Rule[];
  x: number;
  y: number;
  width: number;
  height: number;
  kind: "image" | "diagram" | "formula" | "page";
}

export type Crop = Region & { figure: NonNullable<ProjectedAtom["figure"]> };

function inside(a: ProjectedAtom, r: Region) {
  const cx = a.x + a.width / 2;
  const cy = a.y + a.height / 2;
  return cx >= r.x && cx <= r.x + r.width && cy >= r.y && cy <= r.y + r.height;
}

function equationParts(items: ProjectedAtom[]) {
  const size = items.reduce((n, item) => Math.max(n, item.fontSize), 0);
  const baseline = items.find((a) => a.fontSize === size);
  if (!baseline) return [];
  const base = baseline.y + baseline.height * 0.85;
  return [...items]
    .sort((a, b) => a.x - b.x || a.y - b.y)
    .map((item, i, ordered): EquationPart => {
      const dy = item.y + item.height * 0.85 - base;
      const prev = ordered[i - 1];
      const script =
        item.fontSize < size * 0.88 && Math.abs(dy) > size * 0.22
          ? dy < 0
            ? "sup"
            : "sub"
          : undefined;
      const gap = prev && item.x - prev.x - prev.width;
      const space = !script && prev && (prev.spaceAfter || gap > size * 0.14);
      return { text: (space ? " " : "") + item.str, script };
    });
}

// A standalone fraction bar must separate two short centred runs. A line
// under prose, a table ruling or multiple baselines is insufficient evidence.
function stackedFraction(rule: Rule, atoms: ProjectedAtom[]): Region | null {
  const { from, to, fixed } = rule;
  if (rule.vertical || to - from < 8 || to - from > 200) return null;
  const above: ProjectedAtom[] = [],
    below: ProjectedAtom[] = [];
  for (const a of atoms) {
    if (a.x >= to || a.x + a.width <= from) continue;
    const dy = a.y + a.height / 2 - fixed;
    if (Math.abs(dy) > a.height * 1.4) continue;
    if (
      a.vertical ||
      a.rtl ||
      a.x < from - 1 ||
      a.x + a.width > to + 1 ||
      Math.abs(dy) < a.height * 0.38
    )
      return null;
    (dy < 0 ? above : below).push(a);
  }
  for (const side of [above, below]) {
    if (!side.length || side.length > 24 || visualRows(side).length !== 1)
      return null;
    side.sort((a, b) => a.x - b.x);
    const last = side[side.length - 1];
    if (
      Math.abs(side[0].x + last.x + last.width - from - to) >
      (to - from) * 0.32
    )
      return null;
    const text = side.map((a) => a.str).join("");
    if (
      text.length > 64 ||
      !/[0-9\p{L}]/u.test(text) ||
      /\p{L}{5,}/u.test(text)
    )
      return null;
  }
  const parts = [...above, ...below];
  const top = Math.min(...above.map((a) => a.y)) - 2;
  const bottom = Math.max(...below.map((a) => a.y + a.height)) + 2;
  const value = (items: ProjectedAtom[]) =>
    equationParts(items)
      .map((a) => a.text)
      .join("");
  return {
    kind: "formula",
    parts,
    x: from - 2,
    y: top,
    width: to - from + 4,
    height: bottom - top,
    fraction: [value(above), value(below)],
  };
}

export function formulaRegions(layout: PdfLayout, bars: Rule[] = []): Region[] {
  const regions: Region[] = [];
  const rows = visualRows(layout.atoms);
  const used = new Set<ProjectedAtom>();
  if (bars.length <= 64 && bars.length * layout.atoms.length <= 500000) {
    for (const bar of bars) {
      const fraction = stackedFraction(bar, layout.atoms);
      if (!fraction) continue;
      // Bars sharing a glyph form an ambiguous stack. Keep the whole
      // expression as one visual and never claim a guessed grouping.
      joinRegion(regions, fraction);
      for (const part of fraction.parts ?? []) used.add(part);
      if (regions.length > 12) return regions;
    }
  }
  for (let i = 0; i < rows.length; i++) {
    const row = rows[i];
    // A shared baseline in two columns is not a licence to crop both.
    for (let start = 0; start < row.length; ) {
      let end = start + 1;
      while (
        end < row.length &&
        row[end].x - row[end - 1].x - row[end - 1].width <
          1.8 * Math.max(row[end].height, row[end - 1].height)
      )
        end++;
      const run = row.slice(start, end);
      start = end;
      if (run.some((a) => a.vertical || used.has(a))) continue;
      const line = run.map((a) => a.str).join(" ");
      if (line.length > 140 || !/[∫∑∏√∂≈≡∇∞±]|[=<>]\s*[-+(\p{L}\d]/u.test(line))
        continue;
      // Do not turn paragraphs containing a comparison into equation images.
      if ((line.match(/\p{L}{4,}/gu)?.length ?? 0) > 3) continue;
      const left = run[0].x;
      const right = run.reduce((v, a) => Math.max(v, a.x + a.width), left);
      const body = run.reduce((a, b) => (a.height >= b.height ? a : b));
      const size = body.height;
      const parts = [...run];
      for (const other of [rows[i - 1], rows[i + 1]]) {
        if (!other) continue;
        for (const a of other) {
          if (
            a.height > size * 0.87 ||
            a.vertical ||
            a.str.length > 10 ||
            used.has(a)
          )
            continue;
          const dx = a.x - left,
            dy = a.y + a.height * 0.85 - body.y - size * 0.85;
          if (
            dx >= 0 &&
            a.x + a.width <= right + size * 1.35 &&
            Math.abs(dy) <= size * 0.93
          )
            parts.push(a);
        }
      }
      if (
        !/[∫∑∏√∂∇∞²³^±×÷]|[+\-*/=<>≈].*[+\-*/=<>≈]/u.test(line) &&
        !equationParts(parts).some((p) => p.script)
      )
        continue;
      const top = parts.reduce((y, a) => Math.min(y, a.y), body.y);
      const bottom = parts.reduce(
        (y, a) => Math.max(y, a.y + a.height),
        body.y,
      );
      const edge = parts.reduce((x, a) => Math.max(x, a.x + a.width), right);
      const pad = Math.max(1, size * 0.24);
      regions.push({
        kind: "formula",
        x: left - pad,
        y: top - pad,
        width: edge - left + pad * 2,
        height: bottom - top + pad * 2,
        parts,
      });
      for (const a of parts) used.add(a);
      if (regions.length > 12) return regions;
    }
  }
  return regions;
}

// When a late stroke bridges two regions, absorb every connected neighbour.
// Restart after each union because the new rectangle may reach an earlier one.
export function joinRegion(regions: Region[], input: Region, gap = 0) {
  let current = input;
  for (let i = 0; i < regions.length; ) {
    const r = regions[i];
    if (
      current.x > r.x + r.width + gap ||
      r.x > current.x + current.width + gap ||
      current.y > r.y + r.height + gap ||
      r.y > current.y + current.height + gap
    ) {
      i++;
      continue;
    }
    regions.splice(i, 1);
    const x = Math.min(r.x, current.x),
      y = Math.min(r.y, current.y);
    const rules =
      r.rules && current.rules && r.rules.length + current.rules.length <= 512
        ? [...r.rules, ...current.rules]
        : undefined;
    const parts =
      r.parts || current.parts
        ? [...new Set([...(r.parts ?? []), ...(current.parts ?? [])])]
        : undefined;
    const complexFormula = !!(
      r.complexFormula ||
      current.complexFormula ||
      (r.parts && current.parts)
    );
    const image = r.kind === "image" || current.kind === "image";
    current = {
      x,
      y,
      width: Math.max(r.x + r.width, current.x + current.width) - x,
      height: Math.max(r.y + r.height, current.y + current.height) - y,
      kind: image ? "image" : parts ? "formula" : "diagram",
      rules,
      parts,
      complexFormula,
    };
    i = 0;
  }
  regions.push(current);
}

// Only merge normalized lines from the same viewport. A rotated scan may use
// a different coordinate system and must stay available as a separate source.
export function scanAtoms(layout: PdfLayout, scan: OcrPageResult) {
  if (
    !Number.isFinite(scan.width) ||
    !Number.isFinite(scan.height) ||
    !(scan.width > 0 && scan.height > 0) ||
    Math.abs((scan.width * layout.height) / (scan.height * layout.width) - 1) >
      0.04
  )
    return [];
  const result: ProjectedAtom[] = [];
  for (const line of scan.lines) {
    const { x, y, w, h } = line;
    if (!validLineBox(line) || !usableRecognition(line.text)) continue;
    const height = h * layout.height;
    result.push({
      str: line.text.trim(),
      x: x * layout.width,
      y: y * layout.height,
      width: w * layout.width,
      height,
      fontSize: height,
      bold: false,
      italic: false,
      rtl: /^[\u0590-\u08ff]/u.test(line.text),
    });
  }
  return result;
}

function overlapsText(line: ProjectedAtom, original: ProjectedAtom) {
  const dx =
    Math.min(line.x + line.width, original.x + original.width) -
    Math.max(line.x, original.x);
  const dy =
    Math.min(line.y + line.height, original.y + original.height) -
    Math.max(line.y, original.y);
  return (
    dx > Math.min(line.width, original.width) * 0.25 &&
    dy > Math.min(line.height, original.height) * 0.4
  );
}

export function composeAdaptive(
  layout: PdfLayout,
  profile: PdfReflowDocumentProfile,
  crops: Crop[],
  recognized: ProjectedAtom[],
  grids: Grid[] = [],
) {
  const tooDense =
    layout.atoms.length * recognized.length > 2_000_000 ||
    recognized.length > 2000;
  if (tooDense) recognized = [];
  const hidden = new Set<ProjectedAtom>();
  let conflict = false;
  const restoredText = new Map<ProjectedAtom, string>();
  const restored: ProjectedAtom[] = [];
  const damaged = (a: ProjectedAtom) =>
    /[\uFFFD\p{Co}]|\(cid:\d+\)/u.test(a.str);
  const key = (s: string) =>
    s.normalize("NFKC").toLowerCase().replace(/\s+/gu, "");
  for (const line of recognized) {
    const normalized = key(line.str);
    if (
      restored.some(
        (a) => overlapsText(line, a) && restoredText.get(a) === normalized,
      )
    )
      continue;
    const overlaps = layout.atoms.filter((a) => overlapsText(line, a));
    if (overlaps.length) {
      // Never delete intact text on the basis of a partial OCR intersection.
      // Replace a damaged run only if every intact fragment survives in order.
      if (!overlaps.some(damaged) || overlaps.some((a) => hidden.has(a)))
        continue;
      let rest = key(line.str);
      let safe = true;
      for (const atom of overlaps) {
        const original = key(
          atom.str.replace(/[\uFFFD\p{Co}]|\(cid:\d+\)/gu, ""),
        );
        const at = rest.indexOf(original);
        if (at < 0) {
          safe = false;
          break;
        }
        rest = rest.slice(at + original.length);
      }
      if (!safe) {
        conflict = true;
        continue;
      }
      for (const atom of overlaps) hidden.add(atom);
    }
    restored.push(line);
    restoredText.set(line, normalized);
  }
  const native = layout.atoms.filter((a) => !hidden.has(a));
  const merged = [...native, ...restored];
  const added = restored.length;
  const tables: ProjectedAtom[] = [];
  const cells = new Set<ProjectedAtom>();
  for (const grid of grids) {
    for (const atom of grid.members) cells.add(atom);
    tables.push(grid.atom);
  }
  const figures: ProjectedAtom[] = [];
  const equations = new Set<ProjectedAtom>();
  for (const r of crops) {
    // Leave selectable text in the document even for a printed equation.
    // Do not repeat an entire scanned page behind its recognized paragraphs.
    if (
      r.kind === "image" &&
      merged.filter((a) => inside(a, r)).length >= 4 &&
      r.width * r.height > layout.width * layout.height * 0.8
    )
      continue;
    const formula =
      r.kind === "formula"
        ? (r.parts ?? merged.filter((a) => inside(a, r))).filter(
            (a) => !hidden.has(a) && !equations.has(a) && !cells.has(a),
          )
        : [];
    for (const atom of formula) equations.add(atom);
    const equation = r.complexFormula
      ? visualRows(formula).flatMap((row, i) => [
          ...(i ? [{ text: "\n" }] : []),
          ...equationParts(row),
        ])
      : equationParts(formula);
    const fraction =
      formula.length === r.parts?.length ? r.fraction : undefined;
    const str = fraction
      ? fraction.join("\n")
      : equation.map((p) => p.text).join("");
    figures.push({
      str,
      figure: r.figure,
      equation,
      fraction,
      x: r.x,
      y: r.y,
      width: r.width,
      height: 1,
      fontSize: profile.bodyFontSize,
      bold: false,
      italic: false,
      rtl: false,
    });
  }
  const rebuilt =
    !figures.length && !added && !tables.length
      ? { html: layout.digital.html, plain: layout.digital.plainText }
      : reconstruct(
          [
            ...merged.filter((a) => !equations.has(a) && !cells.has(a)),
            ...figures,
            ...tables,
          ],
          layout.width,
          profile,
        );
  const annotated = linkFootnotes(rebuilt.html);
  return {
    html: annotated,
    plain: rebuilt.plain,
    added,
    figures: figures.length,
    tables: tables.length,
    conflict,
    uncertain:
      conflict ||
      crops.some((r) => r.complexFormula) ||
      tooDense ||
      (!added && layout.digital.needsRecognition) ||
      /[\uFFFD\p{Co}]|\(cid:\d+\)/u.test(rebuilt.plain) ||
      !rebuilt.plain.trim(),
  };
}

/** A saved scan with incomplete geometry can still be read as a whole.
 * Never let this fallback undo a decision to preserve conflicting native text. */
export function preferFullScan(
  usedOcr: boolean,
  result: { incompleteScan: boolean; conflict: boolean; added: number },
) {
  return (
    usedOcr && !result.conflict && (result.incompleteScan || !result.added)
  );
}

// Only match explicit numbered references with a corresponding paragraph.
// Input is the engine's escaped HTML. Never scan HTML attributes for markers.
export function linkFootnotes(html: string) {
  const ids = new Set<string>();
  const marked = html.replace(
    /<p>\[(\d{1,3})\]\s+(?=\S)/g,
    (start, id: string) => {
      if (ids.has(id)) return start;
      ids.add(id);
      return '<p id="hr-pdf-note-' + id + '" role="doc-footnote">[' + id + "] ";
    },
  );
  if (!ids.size) return html;
  return marked.replace(
    /<[^>]+>|[^\s>](?:\s*)\[(\d{1,3})\]/g,
    (match, id?: string) => {
      if (!id || !ids.has(id)) return match;
      return (
        match.slice(0, -id.length - 2) +
        '<a role="doc-noteref" href="#hr-pdf-note-' +
        id +
        '">[' +
        id +
        "]</a>"
      );
    },
  );
}

// A visual continuation preserves the physical page's own text offsets, search
// hits and read-aloud stream. Never move words into a neighbouring page's DOM.
export function continueParagraph(previous: PdfLayout, currentHtml: string) {
  if (
    !/^<p>(?:<(?:em|strong)>)*\p{Ll}/u.test(currentHtml) ||
    !previous.digital.html.endsWith("</p>") ||
    previous.digital.needsRecognition
  )
    return currentHtml;
  const paragraph =
    previous.digital.plainText.split("\n\n").at(-1)?.trim() ?? "";
  const tail = paragraph.split(/[.!?。！？]\s+/u).at(-1) ?? "";
  if (!/[\p{L},;\u00ad-]$/u.test(tail) || tail.length < 3) return currentHtml;
  const context =
    tail.length > 180 ? "… " + tail.slice(-170).replace(/^\S*\s/u, "") : tail;
  const prefix = /[\u00ad-]$/u.test(context)
    ? context.slice(0, -1)
    : context + " ";
  return (
    '<p data-hr-continuation="' +
    escapeHtml(prefix) +
    '">' +
    currentHtml.slice(3)
  );
}
