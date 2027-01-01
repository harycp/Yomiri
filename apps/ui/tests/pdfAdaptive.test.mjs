import test from "node:test";
import assert from "node:assert/strict";
import { sampleDocument, word } from "./reflowFixtures.mjs";
import {
  analyzePdfDocumentProfile,
  readPdfLayout,
  selectPdfText,
} from "../src/lib/pdfReflowEngine.ts";
import {
  composeAdaptive,
  continueParagraph,
  formulaRegions,
  linkFootnotes,
  scanAtoms,
} from "../src/lib/pdfAdaptive.ts";

async function layoutFor(items) {
  const doc = sampleDocument(1, () => items);
  const profile = await analyzePdfDocumentProfile(doc);
  return { layout: await readPdfLayout(doc, 0, profile), profile };
}
const image = {
  x: 40,
  y: 200,
  width: 210,
  height: 110,
  kind: "image",
  figure: {
    data: "data:image/jpeg;base64,AA==",
    label: "A & B",
    width: 420,
    height: 220,
  },
};

test("keep mixed figures in reading order, preserve text, and reject overlapping OCR", async () => {
  const { layout, profile } = await layoutFor([
    word("Awal.", 40, 100),
    word("Gambar 1.", 40, 332),
  ]);
  const scan = scanAtoms(layout, {
    width: 1200,
    height: 1600,
    lines: [
      { text: "Awal.", x: 0.07, y: 0.113, w: 0.3, h: 0.015 },
      { text: "Catatan <svg>.", x: 0.07, y: 0.29, w: 0.27, h: 0.015 },
      { text: "Invalid", x: NaN, y: 0.4, w: 0.1, h: 0.2 },
    ],
  });
  const result = composeAdaptive(layout, profile, [image], scan);
  assert.equal(result.added, 1);
  assert.equal(result.figures, 1);
  assert.match(
    result.html,
    /Awal\.[\s\S]+<figure[\s\S]+A &amp; B[\s\S]+Catatan &lt;svg&gt;[\s\S]+Gambar 1/,
  );
  assert.equal(result.plain.match(/Awal/g).length, 1);
  assert.equal(layout.atoms.length, 2);
  assert.deepEqual(
    scanAtoms(layout, { width: 800, height: 600, lines: [] }),
    [],
  );
});

test("formulas receive a crop while ordinary prose and references stay selectable", async () => {
  const { layout } = await layoutFor([
    word("E = mc²", 40, 110),
    word("Bab 2 [1]", 40, 170),
  ]);
  const regions = formulaRegions(layout);
  assert.equal(regions.length, 1);
  assert.ok(regions[0].x <= 40 && regions[0].y < 110);
});

test("only explicit matching footnotes become popup references", () => {
  const html = "<p>Teori [1] dan [2].</p>\n<p>[1] Teks &lt;aman&gt;.</p>";
  const linked = linkFootnotes(html);
  assert.match(linked, /role="doc-noteref" href="#hr-pdf-note-1"/);
  assert.match(linked, /id="hr-pdf-note-1" role="doc-footnote"/);
  assert.equal(linked.replace(/<[^>]+>/g, ""), html.replace(/<[^>]+>/g, ""));
  assert.doesNotMatch(linked, /note-2/);
});

test("continuation never changes page text, headings or independent sentences", async () => {
  const { layout } = await layoutFor([
    word('Awal. Ia menulis "buku" <lama> di perpus-', 40, 600),
  ]);
  const next = "<p>takaan kota.</p>";
  const joined = continueParagraph(layout, next);
  assert.match(joined, /&quot;buku&quot; &lt;lama&gt; di perpus">takaan/);
  assert.equal(joined.replace(/<[^>]+>/g, ""), "takaan kota.");
  for (const html of ["<h1>Bab baru</h1>", "<p>Judul</p>"])
    assert.equal(continueParagraph(layout, html), html);
  const complete = await layoutFor([word("Selesai.", 40, 500)]);
  assert.equal(continueParagraph(complete.layout, next), next);
});

test("two-column numerical data remains a table, prose and years in a sentence do not", async () => {
  const table = await layoutFor(
    ["Jumlah", "100", "200"].flatMap((v, i) => [
      word(["Nama", "A", "B"][i], 40, 100 + i * 17, 60),
      word(v, 280, 100 + i * 17, 55),
    ]),
  );
  assert.match(
    table.layout.digital.html,
    /hr-pdf-table.*<td>B<\/td><td>200<\/td>/s,
  );
  const article = await layoutFor(
    [0, 1, 2].flatMap((i) => [
      word("Two columns.", 40, 100 + i * 17),
      word("In 2026.", 320, 100 + i * 17),
    ]),
  );
  assert.doesNotMatch(article.layout.digital.html, /<table>/);
});

test("a longer corrupt scan never silently replaces readable text", async () => {
  const { layout } = await layoutFor([word("Kata yang benar.", 40, 100)]);
  const scan = { plainText: "\uFFFD".repeat(300), lines: [] };
  assert.equal(selectPdfText(layout.digital, scan, "auto").usedOcr, false);
  assert.equal(selectPdfText(layout.digital, scan, "image").usedOcr, true);
});

test("large books have bounded profile sampling and stable physical page indices", async () => {
  const doc = sampleDocument(10000);
  const seen = [];
  const get = doc.getPage;
  doc.getPage = async (n) => {
    seen.push(n);
    return get(n);
  };
  const profile = await analyzePdfDocumentProfile(doc);
  assert.equal(await analyzePdfDocumentProfile(doc), profile);
  assert.equal(seen.length, 12);
  const layout = await readPdfLayout(doc, 48, profile);
  const before = structuredClone(layout.digital);
  composeAdaptive(layout, profile, [image], []);
  assert.deepEqual(layout.digital, before);
  assert.equal(layout.digital.pageIndex, 48);
  assert.equal(seen.at(-1), 49);
});
test("damaged glyphs are replaced only where a scan overlaps the original line", async () => {
  const { layout, profile } = await layoutFor([
    word("\uFFFD\uFFFD\uFFFD", 40, 100),
    word("Teks digital yang benar.", 40, 300),
  ]);
  const recovered = scanAtoms(layout, {
    width: 600,
    height: 800,
    lines: [{ text: "Teks dipulihkan.", x: 0.07, y: 0.112, w: 0.3, h: 0.015 }],
  });
  const result = composeAdaptive(layout, profile, [], recovered);
  assert.match(
    result.plain,
    /Teks dipulihkan\.[\s\S]+Teks digital yang benar\./,
  );
  assert.doesNotMatch(result.plain, /\uFFFD/);
  assert.ok(composeAdaptive(layout, profile, [], []).uncertain);
});

test("a formula remains selectable exactly once and keeps inline markup escaped", async () => {
  const { layout, profile } = await layoutFor([word("x = a + b < 4", 40, 210)]);
  const result = composeAdaptive(
    layout,
    profile,
    [{ ...image, kind: "formula" }],
    [],
  );
  assert.equal(result.plain, "x = a + b < 4");
  assert.equal(result.html.match(/x = a/g).length, 1);
  assert.match(result.html, /figcaption.*&lt; 4/);
});

test("right-to-left columns have a stable reading order around a wide figure", async () => {
  const { layout, profile } = await layoutFor(
    [100, 116].flatMap((y, i) => [
      word("يسار" + i, 40, y, 180, 12, { dir: "rtl" }),
      word("يمين" + i, 340, y, 180, 12, { dir: "rtl" }),
    ]),
  );
  const result = composeAdaptive(
    layout,
    profile,
    [{ ...image, width: 480 }],
    [],
  );
  assert.match(
    result.html,
    /يمين0[\s\S]+يمين1[\s\S]+يسار0[\s\S]+يسار1[\s\S]+figure/,
  );
});
