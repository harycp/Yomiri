/** Bounded analysis of the straight rules in a PDF.js drawing.
 * A semantic table requires a closed outer frame and unambiguous rectangular
 * cells. An unsupported drawing remains available as a visual crop.
 */
import type { ProjectedAtom, TableCell } from "./pdfReflowEngine.ts";

export type Rule = {
  vertical: boolean;
  fixed: number;
  from: number;
  to: number;
};
export interface Grid {
  atom: ProjectedAtom;
  members: ProjectedAtom[];
}
const tolerance = 1.25;
const near = (a: number, b: number) => Math.abs(a - b) <= tolerance;

// The packed DrawOPS values used by the pinned PDF.js worker are internal.
// Reject any unfamiliar operator rather than interpreting its coordinates.
export function pathRules(input: unknown, matrix: number[]): Rule[] | null {
  if (!(input instanceof Float32Array) || input.length > 4096) return null;
  const [a, b, c, d, e, f] = matrix;
  let x = 0,
    y = 0,
    startX = 0,
    startY = 0,
    started = false;
  const rules: Rule[] = [];
  for (let i = 0; i < input.length; ) {
    const op = input[i++];
    if (op !== 0 && op !== 1 && op !== 4) return null;
    let u = startX,
      v = startY;
    if (op !== 4) {
      const px = input[i++],
        py = input[i++];
      u = a * px + c * py + e;
      v = b * px + d * py + f;
      if (!Number.isFinite(u) || !Number.isFinite(v)) return null;
    }
    if (op === 0) {
      startX = u;
      startY = v;
      started = true;
    } else if (!started) return null;
    else if (!near(x, u) || !near(y, v)) {
      if (!near(x, u) && !near(y, v)) return null;
      const vertical = near(x, u);
      const first = vertical ? y : x,
        last = vertical ? v : u;
      rules.push({
        vertical,
        fixed: vertical ? x : y,
        from: Math.min(first, last),
        to: Math.max(first, last),
      });
      if (rules.length > 512) return null;
    }
    x = u;
    y = v;
  }
  return rules;
}

function axis(rules: Rule[], vertical: boolean) {
  const positions = rules
    .filter((r) => r.vertical === vertical)
    .map((r) => r.fixed)
    .sort((a, b) => a - b);
  const result: number[] = [];
  for (const value of positions) {
    if (!result.length || !near(result[result.length - 1], value))
      result.push(value);
  }
  return result;
}

function border(
  rules: Rule[],
  vertical: boolean,
  fixed: number,
  from: number,
  to: number,
) {
  let cursor = from;
  for (const rule of rules) {
    if (
      rule.vertical !== vertical ||
      !near(rule.fixed, fixed) ||
      rule.to <= from + tolerance ||
      rule.from >= to - tolerance
    )
      continue;
    if (rule.from > cursor + tolerance) return null;
    cursor = Math.max(cursor, rule.to);
    if (cursor >= to - tolerance) return true;
  }
  return cursor === from ? false : null;
}

export function ruledTable(
  rules: Rule[],
  atoms: ProjectedAtom[],
  body: number,
): Grid | null {
  if (rules.length < 6 || rules.length > 512) return null;
  const xs = axis(rules, true),
    ys = axis(rules, false);
  const w = xs.length - 1,
    h = ys.length - 1;
  if (w < 2 || w > 24 || h < 2 || h > 100 || w * h > 600) return null;
  for (const coords of [xs, ys])
    if (coords.some((v, i) => i > 0 && v - coords[i - 1] < 4)) return null;
  const sorted = [...rules].sort((a, b) => a.from - b.from);
  for (const r of sorted) {
    const range = r.vertical ? ys : xs;
    if (
      r.from < range[0] - tolerance ||
      r.to > range[range.length - 1] + tolerance
    )
      return null;
  }
  const walls = ys
    .slice(0, h)
    .map((y, i) => xs.map((x) => border(sorted, true, x, y, ys[i + 1])));
  const floors = ys.map((y) =>
    xs.slice(0, w).map((x, j) => border(sorted, false, y, x, xs[j + 1])),
  );
  if (
    walls.some((row) => row.includes(null) || !row[0] || !row[w]) ||
    floors.some(
      (row, k) =>
        row.includes(null) || ((k === 0 || k === h) && row.includes(false)),
    )
  )
    return null;
  // Grow right then down, verifying every interior and exterior edge. This
  // rejects L-shaped or partially drawn cells and overlapping spans.
  type Cell = TableCell & {
    left: number;
    right: number;
    top: number;
    bottom: number;
    items: ProjectedAtom[];
  };
  const slots: Cell[][] = Array.from({ length: h }, () => []);
  const rows: Cell[][] = Array.from({ length: h }, () => []);
  for (let i = 0; i < h; i++)
    for (let j = 0; j < w; j++) {
      if (slots[i][j]) continue;
      let stop = j + 1,
        bottom = i + 1;
      while (stop < w && !walls[i][stop]) stop++;
      while (bottom < h && !floors[bottom][j]) bottom++;
      const cell: Cell = {
        left: xs[j],
        right: xs[stop],
        top: ys[i],
        bottom: ys[bottom],
        value: "",
        rows: bottom - i,
        cols: stop - j,
        items: [],
      };
      for (let y = i; y < bottom; y++)
        for (let x = j; x < stop; x++) {
          if (
            slots[y][x] ||
            walls[y][x] !== (x === j) ||
            walls[y][x + 1] !== (x + 1 === stop) ||
            floors[y][x] !== (y === i) ||
            floors[y + 1][x] !== (y + 1 === bottom)
          )
            return null;
          slots[y][x] = cell;
        }
      rows[i].push(cell);
    }
  const members: ProjectedAtom[] = [];
  for (const atom of atoms) {
    const cx = atom.x + atom.width / 2,
      cy = atom.y + atom.height / 2;
    if (cx < xs[0] || cy < ys[0] || cx >= xs[w] || cy >= ys[h]) continue;
    const x = xs.findIndex((v) => v > cx) - 1,
      y = ys.findIndex((v) => v > cy) - 1;
    const cell = slots[y]?.[x];
    if (
      !cell ||
      /[\uFFFD\p{Co}]|\(cid:\d+\)/u.test(atom.str) ||
      atom.vertical ||
      atom.figure ||
      atom.x < cell.left - tolerance ||
      atom.x + atom.width > cell.right + tolerance ||
      atom.y < cell.top - tolerance ||
      atom.y + atom.height > cell.bottom + tolerance
    )
      return null;
    cell.items.push(atom);
    members.push(atom);
  }
  if (
    rows.filter((row) => row.some((c) => c.items.length)).length < 2 ||
    rows.flat().filter((c) => c.items.length).length < 3
  )
    return null;
  const table = rows.map((row) =>
    row.map(({ items, rows, cols }) => {
      const rtl = items.filter((a) => a.rtl).length > items.length / 2;
      items.sort((a, b) =>
        Math.abs(a.y - b.y) > tolerance
          ? a.y - b.y
          : rtl
            ? b.x - a.x
            : a.x - b.x,
      );
      let value = "";
      for (const [i, item] of items.entries()) {
        const prev = items[i - 1];
        if (
          prev &&
          (prev.spaceAfter ||
            !near(item.y, prev.y) ||
            Math.max(
              prev.x - item.x - item.width,
              item.x - prev.x - prev.width,
            ) >
              0.15 * item.fontSize)
        )
          value += " ";
        value += item.str;
      }
      return { value, rows, cols };
    }),
  );
  return {
    members,
    atom: {
      str: "",
      x: xs[0],
      y: ys[0],
      height: 1,
      width: xs[w] - xs[0],
      fontSize: body,
      bold: false,
      italic: false,
      rtl: false,
      table,
    },
  };
}
