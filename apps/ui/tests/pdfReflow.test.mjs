import test from "node:test";
import assert from "node:assert/strict";
import {
  analyzePdfDocumentProfile,
  reflowPdfPage,
  buildReflowHtmlFromOcr,
} from "../src/lib/pdfReflowEngine.ts";

function item(str, x, y, width = 180, size = 12, extra = {}) {
  return {
    str,
    width,
    height: size,
    transform: [size, 0, 0, size, x, 800 - y],
    ...extra,
  };
}
const viewport = {
  rotation: 0,
  width: 600,
  height: 800,
  userUnit: 1,
  convertToViewportPoint: (x, y) => [x, 800 - y],
};
function documentWith(...pages) {
  return {
    numPages: pages.length,
    async getPage(n) {
      return {
        getViewport: () => viewport,
        async getTextContent() {
          if (pages[n - 1] instanceof Error) throw pages[n - 1];
          return { items: pages[n - 1], styles: {} };
        },
      };
    },
  };
}
async function flow(doc, scan = null, mode = "auto") {
  return reflowPdfPage(
    doc,
    0,
    await analyzePdfDocumentProfile(doc),
    scan,
    mode,
  );
}

test("a short two-column article stays in order around spanning headings", async () => {
  const doc = documentWith([
    item("Buku dan kehidupan sehari-hari", 50, 110, 500, 22),
    item("kiri awal", 50, 150),
    item("kanan awal", 320, 150),
    item("kiri akhir.", 50, 170),
    item("kanan akhir.", 320, 170),
    item("Bagian tengah", 50, 240, 465, 18),
    item("bawah satu", 50, 270),
    item("bawah tiga", 320, 270),
    item("bawah dua.", 50, 290),
    item("bawah empat.", 320, 290),
  ]);
  assert.equal(analyzePdfDocumentProfile(doc), analyzePdfDocumentProfile(doc));
  const result = await flow(doc);
  assert.match(result.html, /<h1>Buku dan kehidupan sehari-hari<\/h1>/);
  assert.match(
    result.plainText,
    /kiri awal kiri akhir\.\s+kanan awal kanan akhir\.\s+Bagian tengah\s+bawah satu bawah dua\.\s+bawah tiga bawah empat\./,
  );
});

test("staggered columns and right-to-left columns read in the correct direction", async () => {
  const doc = documentWith([
    item("one", 50, 100),
    item("three", 340, 110),
    item("two", 50, 120),
    item("four", 340, 130),
  ]);
  assert.equal((await flow(doc)).plainText, "one two\n\nthree four");
  const arabic = (text, x, y) => item(text, x, y, 180, 12, { dir: "rtl" });
  const rtl = documentWith([
    arabic("مرة", 40, 110),
    arabic("أهلا", 320, 110),
    arabic("أخرى", 40, 128),
    arabic("بكم", 320, 128),
  ]);
  assert.equal((await flow(rtl)).plainText, "أهلا بكم\n\nمرة أخرى");
});

test("remove complete repeated margin lines and page numbers without deleting shared words", async () => {
  const doc = documentWith(
    ...[1, 2, 3].map((n) => [
      item("The", 45, 23, 19),
      item("Book " + n, 70, 23, 60),
      item("The", 45, 62, 19),
      item(["garden", "library", "river"][n - 1], 70, 62, 60),
      item("Main body and paragraph.", 45, 150),
      item(String(n), 290, 789, 10),
    ]),
  );
  assert.equal(
    (await flow(doc)).plainText,
    "The garden\n\nMain body and paragraph.",
  );
});

test("keep explicit spaces, remove duplicate overprint and escape HTML with balanced formatting", async () => {
  const bold = { fontName: "BoldItalic" };
  const doc = documentWith([
    item("Sebuah", 40, 100, 48),
    item("Sebuah", 40, 100, 48),
    item(" ", 88, 100, 1),
    item("perpus-", 89, 100, 48, 12, bold),
    item("takaan <img> & buku.", 40, 117, 200),
  ]);
  const result = await flow(doc);
  assert.equal(result.plainText, "Sebuah perpustakaan <img> & buku.");
  assert.match(
    result.html,
    /<em><strong>perpus<\/strong><\/em>takaan &lt;img&gt; &amp; buku\./,
  );
});

test("Japanese line breaks don't add spaces, lists remain distinct", async () => {
  const doc = documentWith([
    item("本を", 40, 100),
    item("読む", 40, 116),
    item("• Buku", 40, 158),
    item("• Novel", 40, 180),
  ]);
  const result = await flow(doc);
  assert.match(result.html, /<p>本を読む<\/p>/);
  assert.match(result.html, /<ul><li>Buku<\/li><li>Novel<\/li><\/ul>/);
});

test("corrupt text, missing streams and images select recognition, short digital titles remain usable", async () => {
  const scan = { plainText: "Teks tersimpan <aman>.", lines: [] };
  for (const page of [
    [],
    [item("\ufffd".repeat(45), 50, 135)],
    new Error("invalid stream"),
  ]) {
    const doc = documentWith(page);
    assert.equal((await flow(doc)).needsRecognition, true);
    assert.equal(
      (await flow(doc, scan)).html,
      "<p>Teks tersimpan &lt;aman&gt;.</p>",
    );
  }
  const title = documentWith([item("Epilog", 50, 140)]);
  assert.equal((await flow(title)).needsRecognition, false);
  const doc = documentWith([
    item("This text belongs to a complete digital page.", 50, 130),
  ]);
  assert.equal((await flow(doc, scan)).usedOcr, false);
  assert.equal((await flow(doc, scan, "image")).usedOcr, true);
  assert.equal((await flow(doc, scan, "digital")).usedOcr, false);
});

test("use normalized recognition geometry for columns and preserve paragraphs for plain scans", () => {
  const lines = ["Left", "Right", "first", "second"].map((text, i) => ({
    text,
    x: i % 2 ? 0.54 : 0.1,
    y: i >= 2 ? 0.23 : 0.2,
    w: 0.33,
    h: 0.02,
  }));
  const result = buildReflowHtmlFromOcr({
    width: 800,
    height: 1200,
    lines,
    plainText: "Left Right first second",
  });
  assert.equal(result.plain, "Left first\n\nRight second");
  assert.equal(
    buildReflowHtmlFromOcr({ lines: [], plainText: "seko-\r\nlah\r\n\r\nbaru" })
      .plain,
    "sekolah\n\nbaru",
  );
});

test("aligned numeric tables preserve row association and escape cells", async () => {
  const rows = [
    ["Buku", "2022", "2023"],
    ["A < B", "100", "150"],
    ["C", "200", "250"],
  ];
  const doc = documentWith(
    rows.flatMap((row, y) =>
      row.map((str, x) => item(str, 40 + x * 170, 120 + y * 17, 60)),
    ),
  );
  const result = await flow(doc);
  assert.match(
    result.html,
    /<tr><td>A &lt; B<\/td><td>100<\/td><td>150<\/td><\/tr>/,
  );
  assert.match(result.plainText, /C\t200\t250/);
});

test("normalize rotated pages using the dominant text matrix", async () => {
  const doc = documentWith([item("First", 45, 100), item("last", 45, 117)]);
  const page = await doc.getPage(1);
  const rotated = {
    ...viewport,
    rotation: 90,
    clone: ({ rotation }) => {
      assert.equal(rotation, 0);
      return viewport;
    },
  };
  doc.getPage = async () => ({ ...page, getViewport: () => rotated });
  assert.equal((await flow(doc)).plainText, "First last");
});
