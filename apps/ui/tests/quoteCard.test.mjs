import test from "node:test";
import assert from "node:assert/strict";
import { coverPalette, templates, layoutQuote, renderQuote, wrapQuote } from "../src/lib/quoteCard.ts";

const measure = (font, text) =>
  Array.from(text).length * Number(font.match(/(\d+)px/)[1]) * 0.52;

const data = {
  quote: "Membaca & mengingat <dunia>.",
  noteContent: "Catatan rahasia",
  bookTitle: 'Sebuah "judul" & <script>alert(0)</script>',
  bookAuthor: "Nama penulis",
  chapterTitle: "Bagian awal",
  percentage: 37.5,
};
const options = {
  data, palette: "Editorial", showProgress: false, cover: null, stamp: "", index: 0,
};

test("quote cards have exact social dimensions and a protected Story area", () => {
  for (const [format, w, h] of [
    ["4:5", 1080, 1350], ["9:16", 1080, 1920], ["1:1", 1080, 1080], ["16:9", 1920, 1080],
  ]) {
    const layout = layoutQuote(format, data.quote, "", measure);
    assert.deepEqual([layout.w, layout.h], [w, h]);
    const svg = renderQuote(layout, options, measure);
    assert.ok(svg.includes(`viewBox="0 0 ${w} ${h}"`));
    if (format === "9:16") {
      assert.ok(layout.top >= 250 && h - layout.bottom >= 300);
    }
  }
});

test("no raw book markup, hidden progress or private note in exported SVG", () => {
  const layout = layoutQuote("4:5", data.quote, "", measure);
  const svg = renderQuote(layout, options, measure);
  assert.ok(svg.includes("&amp;") && svg.includes("&lt;dunia&gt;"));
  assert.doesNotMatch(svg, /<script>|37\.5%|Catatan rahasia|<image/);
  const enabled = renderQuote(layoutQuote("4:5", data.quote, data.noteContent, measure),
    { ...options, showProgress: true }, measure);
  assert.match(enabled, /37\.5%/);
  assert.match(enabled, /Catatan rahasia/);
});

test("carousel preserves the entire text and keeps all slides above the footer", () => {
  const quote = "Belajar memahami diri sendiri. ".repeat(114).trim();
  const note = "Baca lagi besok. ".repeat(52).trim();
  for (const format of ["9:16", "1:1", "4:5", "16:9", "auto"]) {
    const layout = layoutQuote(format, quote, note, measure);
    assert.ok(layout.slides.length > 1);
    assert.equal(layout.slides.flatMap(s => s.quote).join(" "), quote);
    assert.equal(layout.slides.flatMap(s => s.note).join(" "), note);
    for (const slide of layout.slides) {
      const height = (slide.quote.length ? 108 : 0) + slide.quote.length * layout.leading
        + (slide.quote.length && slide.note.length ? 36 : 0) + slide.note.length * 46;
      assert.ok(height > 0 && height <= layout.bodyBottom - layout.bodyTop);
    }
  }
});

test("long words, explicit breaks and joined emoji wrap at grapheme boundaries", () => {
  const glyph = "👩🏽‍💻";
  assert.deepEqual(wrapQuote(glyph.repeat(4), 4, "", (_, s) => Array.from(s).length), Array(4).fill(glyph));
  assert.deepEqual(wrapQuote("日月星辰\nHai", 3, "", (_, s) => s.length), ["日月星", "辰", "Hai"]);
  const word = "a".repeat(140);
  assert.equal(wrapQuote(word, 100, "42px", measure).join(""), word);
});

test("all six compositions preserve the text, keep note opt-in and escape emphasis", () => {
  const results = new Set();
  for (const style of templates) {
    const layout = layoutQuote("1:1", data.quote, "", measure, style, true);
    const svg = renderQuote(layout, { ...options, phrase: "& mengingat", emphasis: "bold", cover: "data:image/png;base64,AAA" }, measure);
    assert.match(svg, /<tspan font-weight="700">/);
    assert.doesNotMatch(svg, /<script>|Catatan rahasia|NaN|undefined/);
    assert.equal(layout.slides.flatMap(s => s.quote).join(" "), data.quote);
    results.add(svg);
  }
  assert.equal(results.size, 6);
});

test("local cover palette stays readable for extreme and transparent samples", () => {
  function luminance(hex) {
    const [r,g,b] = hex.slice(1).match(/../g).map(pair => {
      const c = parseInt(pair,16) / 255;
      return c < .04045 ? c / 12.92 : ((c + .055) / 1.055) ** 2.4;
    });
    return .2126*r + .7152*g + .0722*b;
  }
  for (const r of [0,110,255]) for (const g of [0,120,255]) for (const b of [0,255]) {
    const palette = coverPalette(new Uint8ClampedArray([r,g,b,255,255,255,255,0]));
    const paper = luminance(palette.paper);
    for (const shade of [palette.ink, palette.muted]) {
      const ink = luminance(shade);
      assert.ok((Math.max(ink,paper)+.05) / (Math.min(ink,paper)+.05) >= 4.5);
    }
  }
});

test("quote cards omit chapter and page labels even with progress enabled", () => {
  for (const style of templates) {
    for (const format of ["9:16", "4:5", "1:1", "16:9", "auto"]) {
      const story = { ...data, chapterTitle: "Halaman 493", quote: "“Pulang,” katanya." };
      const layout = layoutQuote(format, story.quote, "", measure, style);
      const svg = renderQuote(layout, {
        ...options, data: story, showProgress: true, cover: "data:image/png;base64,AAA",
      }, measure);
      assert.doesNotMatch(svg, /Halaman 493|>“<\/text>/);
      assert.match(svg, /“Pulang,”/);
      assert.match(svg, /37\.5%/);
      const labels = [...svg.matchAll(/<text x="[^"]+" y="([^"]+)"[^>]*>(.*?)<\/text>/g)];
      assert.deepEqual(labels.filter(m => Number(m[1]) < layout.bodyTop).map(m => m[2]), ["Yomiri"]);
      assert.ok(labels.some(m => m[2] === "37.5%" && Number(m[1]) > layout.bodyBottom));
    }
  }
});

test("a long title can use two lines without obscuring the author or carousel counter", () => {
  const title = "Jalan pulang melewati sungai dan hutan di perbatasan kota";
  const layout = layoutQuote("1:1", "Membaca pelan. ".repeat(120), "", measure);
  const svg = renderQuote(layout, {
    ...options, data: {...data, bookTitle: title}, showProgress:true, cover:"data:image/png;base64,AAA",
  }, measure);
  const lines = [...svg.matchAll(/<text x="[^"]+" y="([^"]+)"[^>]*>(.*?)<\/text>/g)]
    .filter(m => Number(m[1]) > layout.bodyBottom);
  assert.equal(lines.slice(0,2).map(m=>m[2]).join(" "),title);
  assert.equal(lines[2][2], data.bookAuthor);
  assert.match(lines[3][2], /^1 \/ /);
  assert.equal(lines[4][2],"37.5%");
  assert.ok(lines.every(m => Number(m[1]) < layout.bottom));
});
