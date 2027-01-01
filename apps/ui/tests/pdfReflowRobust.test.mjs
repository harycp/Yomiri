import { test } from "node:test";
import assert from "node:assert/strict";
import { sampleDocument, word } from "./reflowFixtures.mjs";
import {
  analyzePdfDocumentProfile,
  readPdfLayout,
  buildReflowHtmlFromOcr,
} from "../src/lib/pdfReflowEngine.ts";
import { pathRules, ruledTable } from "../src/lib/pdfGrid.ts";
import {
  preferFullScan,
  joinRegion,
  composeAdaptive,
  formulaRegions,
  scanAtoms,
} from "../src/lib/pdfAdaptive.ts";

async function flow(items) {
  const doc = sampleDocument(1, () => items);
  const profile = await analyzePdfDocumentProfile(doc);
  return { layout: await readPdfLayout(doc, 0, profile), profile };
}
const figure = {
  data: "data:image/jpeg;base64,AA==",
  width: 300,
  height: 60,
  label: "Rumus",
};
test("formula crops never absorb a second column or erase its prose", async () => {
  const { layout, profile } = await flow([
    word("x = a + b", 40, 160, 90),
    word("Read the next column.", 320, 160, 165),
  ]);
  const crops = formulaRegions(layout).map((r) => ({ ...r, figure }));
  assert.equal(crops.length, 1);
  assert.ok(crops[0].x + crops[0].width < 300);
  const result = composeAdaptive(layout, profile, crops, []);
  assert.match(result.html, /<p>Read the next column\.<\/p>/);
  assert.equal(result.plain.match(/Read the next/g).length, 1);
});
test("displayed powers include the raised glyph but not the next line", async () => {
  const { layout, profile } = await flow([
    word("E = mc", 80, 150, 51),
    word("2", 132, 143, 6, 8),
    word("Kalimat setelahnya.", 80, 167, 123),
  ]);
  const crops = formulaRegions(layout).map((r) => ({ ...r, figure }));
  assert.equal(crops.length, 1);
  const result = composeAdaptive(layout, profile, crops, []);
  assert.match(result.html, /E = mc<sup>2<\/sup>/);
  assert.match(result.html, /<p>Kalimat setelahnya\.<\/p>/);
  assert.equal(result.plain.match(/2/g).length, 1);
});
test("three aligned columns with a missing value retain the blank cell", async () => {
  const { layout } = await flow(
    [
      ["Item", "2024", "2025"],
      ["A", "10", "20"],
      ["B", null, "30"],
      ["C", "40", "50"],
    ].flatMap((row, i) =>
      row.flatMap((v, j) =>
        v ? [word(v, 40 + 170 * j, 110 + 17 * i, 52)] : [],
      ),
    ),
  );
  assert.match(
    layout.digital.html,
    /<tr><td>B<\/td><td><\/td><td>30<\/td><\/tr>/,
  );
  assert.match(layout.digital.plainText, /B\t\t30/);
});
test("a valid word next to damaged glyphs in one OCR line is retained exactly once", async () => {
  const { layout, profile } = await flow([
    word("Laut", 40, 120, 25),
    word("���", 72, 120, 42),
    word("Kemudian.", 40, 200, 100),
  ]);
  const lines = scanAtoms(layout, {
    width: 600,
    height: 800,
    lines: [
      {
        x: 40 / 600,
        y: 110 / 800,
        w: 74 / 600,
        h: 12 / 800,
        text: "Laut Flores",
      },
    ],
  });
  const result = composeAdaptive(layout, profile, [], lines);
  assert.equal(result.added, 1);
  assert.equal(result.plain.replace(/\s+/g, " "), "Laut Flores Kemudian.");
});
test("true vertical Japanese text follows columns right-to-left then top-to-bottom", async () => {
  const vertical = (v, x, y) => word(v, x, y, 12, 12, { dir: "ttb" });
  const { layout } = await flow([
    vertical("日", 350, 100),
    vertical("本", 350, 114),
    vertical("読", 330, 100),
    vertical("書", 330, 114),
  ]);
  assert.equal(layout.digital.plainText.replace(/\s+/g, ""), "日本読書");
});
test("mixed RTL rows preserve the order of adjacent LTR tokens", async () => {
  const { layout } = await flow([
    word("الصفحة", 240, 120, 65, 12, { dir: "rtl" }),
    word("2025", 180, 120, 40),
    word("Vol.", 145, 120, 29),
    word("نهاية", 70, 120, 60, 12, { dir: "rtl" }),
  ]);
  assert.equal(layout.digital.plainText, "الصفحة Vol. 2025 نهاية");
});
test("invalid geometry in cached text falls back to complete plain paragraphs", () => {
  const result = buildReflowHtmlFromOcr({
    width: 600,
    height: 800,
    plainText: "Teks utuh.\n\nJangan hilang.",
    lines: [
      { text: "broken", x: NaN, y: 0.1, w: 0.1, h: 1 },
      { text: "other", x: 2, y: 1, w: 1, h: 1 },
    ],
  });
  assert.equal(result.plain, "Teks utuh.\n\nJangan hilang.");
});
test("three staggered columns and a full-width break keep every paragraph in order", async () => {
  const { layout } = await flow([
    word("Introduction", 20, 92, 560, 19),
    ...[0, 1, 2].flatMap((k) =>
      [0, 1, 2].map((n) =>
        word("C" + k + "R" + n, 20 + 192 * k, 140 + 17 * n + 4 * k, 150),
      ),
    ),
    word("Appendix", 20, 250, 560, 19),
  ]);
  const tokens = layout.digital.plainText.match(/C\dR\d/g);
  assert.deepEqual(tokens, [
    "C0R0",
    "C0R1",
    "C0R2",
    "C1R0",
    "C1R1",
    "C1R2",
    "C2R0",
    "C2R1",
    "C2R2",
  ]);
});
test("a page consisting of a scan retains its own rotation", async () => {
  const doc = sampleDocument(1, () => []);
  const page = await doc.getPage(1);
  const vp = page.getViewport();
  page.getViewport = () => ({ ...vp, rotation: 90, clone: () => vp });
  doc.getPage = async () => page;
  const layout = await readPdfLayout(
    doc,
    0,
    await analyzePdfDocumentProfile(doc),
  );
  assert.equal(layout.rotation, 90);
});

const matrix = [1, 0, 0, -1, 40, 362];
const rules = pathRules(
  new Float32Array([
    0, 0, 0, 1, 300, 0, 1, 300, 78, 1, 0, 78, 4, 0, 100, 0, 1, 100, 78, 0, 200,
    0, 1, 200, 52, 0, 0, 52, 1, 300, 52, 0, 100, 26, 1, 300, 26,
  ]),
  matrix,
);
test("closed grid preserves spans, escaped content and the physical text exactly once", async () => {
  const { layout, profile } = await flow([
    word("Island", 50, 302, 40),
    word("Population", 185, 302, 70),
    word("Flores", 50, 330, 55),
    word("2024", 150, 328, 40),
    word("2025", 250, 328, 40),
    word("<script>", 150, 354, 61),
    word("71", 250, 354, 24),
  ]);
  const grid = ruledTable(rules, layout.atoms, 12);
  assert.equal(grid.members.length, 7);
  const result = composeAdaptive(layout, profile, [], [], [grid]);
  assert.match(result.html, /<td colspan="2">Population<\/td>/);
  assert.match(result.html, /<td rowspan="2">Flores<\/td>/);
  assert.match(result.html, /&lt;script&gt;/);
  assert.equal(result.plain.match(/Flores/g).length, 1);
  assert.equal(ruledTable(rules.slice(1), layout.atoms, 12), null);
  assert.equal(
    ruledTable(
      [...rules.slice(0, -1), { ...rules.at(-1), from: 180 }],
      layout.atoms,
      12,
    ),
    null,
  );
  const first = layout.atoms[0];
  for (const change of [{ width: 130 }, { str: "��" }]) {
    assert.equal(
      ruledTable(
        rules,
        [{ ...first, ...change }, ...layout.atoms.slice(1)],
        12,
      ),
      null,
    );
  }
});
test("unknown paths, curves, truncated coordinates and excessive strokes are not grids", () => {
  for (const op of [
    [1, 0, 0],
    [0, 0, 0, 1, 12, 15],
    [0, 0, 0, 2],
    [0, 0],
    [0, NaN, 0],
    new Float32Array(4097),
  ])
    assert.equal(pathRules(new Float32Array(op), matrix), null);
});
test("a late bridge between two vector boxes creates just one illustration", () => {
  const regions = [];
  for (const x of [0, 20, 10])
    joinRegion(regions, { x, y: 10, width: 10, height: 20, kind: "diagram" });
  assert.equal(regions.length, 1);
  assert.equal(regions[0].width, 30);
});
test("uncertain OCR never overwrites a conflicting intact word", async () => {
  const { layout, profile } = await flow([
    word("Jakarta", 40, 120, 44),
    word("���", 90, 120, 38),
  ]);
  const lines = scanAtoms(layout, {
    width: 600,
    height: 800,
    lines: [
      { x: 40 / 600, y: 110 / 800, w: 88 / 600, h: 12 / 800, text: "Bandung" },
    ],
  });
  const result = composeAdaptive(layout, profile, [], lines);
  assert.match(result.plain, /Jakarta/);
  assert.equal(result.added, 0);
  assert.equal(result.uncertain, true);
  assert.equal(
    preferFullScan(true, { ...result, incompleteScan: false }),
    false,
  );
  assert.equal(
    preferFullScan(true, { ...result, incompleteScan: true }),
    false,
  );
});
test("a repeated scan line is ignored without losing a neighbouring label", async () => {
  const { layout, profile } = await flow([]);
  const line = { x: 0.1, y: 0.3, w: 0.15, h: 0.02, text: "Satu" };
  const lines = scanAtoms(layout, {
    width: 600,
    height: 800,
    lines: [line, line, { ...line, x: 0.21, text: "Dua" }],
  });
  const result = composeAdaptive(layout, profile, [], lines);
  assert.equal(result.added, 2);
  assert.equal(result.plain.match(/Satu/g).length, 1);
  assert.match(result.plain, /Dua/);
});
test("stacked expressions retain numerator and denominator without consuming adjacent prose", async () => {
  const { layout, profile } = await flow([
    word("a + b", 85, 145, 31),
    word("c", 98, 165, 7),
    word("Next column.", 260, 146, 88),
  ]);
  const rule = { vertical: false, fixed: 150, from: 80, to: 120 };
  const crops = formulaRegions(layout, [rule]).map((r) => ({ ...r, figure }));
  assert.equal(crops.length, 1);
  const result = composeAdaptive(layout, profile, crops, []);
  assert.match(
    result.html,
    /<mfrac><mtext>a \+ b<\/mtext><mtext>c<\/mtext><\/mfrac>/,
  );
  assert.match(result.html, /<p>Next column\.<\/p>/);
  assert.equal(formulaRegions(layout, [{ ...rule, fixed: 168 }]).length, 0);
});

test("incomplete geometry falls back to the full selected scan only when safe", () => {
  for (const usedOcr of [true, false]) {
    assert.equal(
      preferFullScan(usedOcr, {
        added: 0,
        incompleteScan: true,
        conflict: false,
      }),
      usedOcr,
    );
    assert.equal(
      preferFullScan(usedOcr, {
        added: 1,
        incompleteScan: true,
        conflict: false,
      }),
      usedOcr,
    );
    assert.equal(
      preferFullScan(usedOcr, {
        added: 1,
        incompleteScan: false,
        conflict: false,
      }),
      false,
    );
  }
});
test("outsize OCR input is bounded without losing native text or changing the layout", async () => {
  const { layout, profile } = await flow([
    word("Keep the page intact.", 40, 110),
  ]);
  const before = structuredClone(layout);
  const result = composeAdaptive(
    layout,
    profile,
    [],
    Array(2001).fill(layout.atoms[0]),
  );
  assert.equal(result.uncertain, true);
  assert.equal(result.added, 0);
  assert.equal(result.plain, layout.digital.plainText);
  assert.deepEqual(layout, before);
});
test("split borders resolve correctly under scaling and translation", async () => {
  const { layout } = await flow([
    word("Island", 50, 302, 40),
    word("Population", 185, 302, 70),
    word("Flores", 50, 330, 55),
    word("2024", 150, 328, 40),
    word("2025", 250, 328, 40),
    word("54", 150, 354, 20),
    word("71", 250, 354, 24),
  ]);
  for (const scale of [0.5, 1, 1.25, 3, 5]) {
    const split = rules
      .flatMap((line) => {
        const fixed = line.fixed * scale + 10,
          from = line.from * scale + 10,
          to = line.to * scale + 10;
        return [
          { ...line, fixed, from, to: (from + to) / 2 },
          { ...line, fixed, from: (from + to) / 2, to },
        ];
      })
      .reverse();
    const transformed = layout.atoms.map((a) => ({
      ...a,
      x: a.x * scale + 10,
      y: a.y * scale + 10,
      width: a.width * scale,
      height: a.height * scale,
      fontSize: a.fontSize * scale,
    }));
    const grid = ruledTable(split, transformed, 12 * scale);
    assert.equal(grid.atom.table[0][1].cols, 2);
    assert.equal(grid.atom.table[1][0].rows, 2);
    assert.deepEqual(
      grid.atom.table[2].map((cell) => cell.value),
      ["54", "71"],
    );
  }
});
test("a subscript stays in its equation and HTML-like symbols remain inert", async () => {
  const { layout, profile } = await flow([
    word("y = x", 80, 150, 34),
    word("i", 116, 155, 5, 7),
    word(" < 2", 125, 150, 21),
  ]);
  const crops = formulaRegions(layout).map((r) => ({ ...r, figure }));
  const result = composeAdaptive(layout, profile, crops, []);
  assert.match(result.html, /<sub>i<\/sub>/);
  assert.match(result.html, /&lt; 2/);
});

test("two stacked bars keep one original preview and do not guess a nested grouping", async () => {
  const { layout, profile } = await flow([
    word("a", 100, 145, 6),
    word("b", 100, 165, 6),
    word("c", 100, 185, 6),
  ]);
  const bars = [150, 170].map((fixed) => ({
    vertical: false,
    fixed,
    from: 80,
    to: 126,
  }));
  const crops = formulaRegions(layout, bars).map((r) => ({ ...r, figure }));
  const result = composeAdaptive(layout, profile, crops, []);
  assert.equal(result.figures, 1);
  assert.equal(result.plain.replace(/\s+/g, ""), "abc");
  assert.doesNotMatch(result.html, /<mfrac>/);
  assert.equal(result.uncertain, true);
});
