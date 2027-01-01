import test from "node:test";
import assert from "node:assert/strict";
import {
  languageOf,
  createGlossary,
  baseForms,
  phrasebook,
} from "../src/lib/readerLanguage.ts";
import {
  extractPlainTextReadAloudSegments,
  planSpeech,
  pauseAfter,
  duration,
  skipSpeech,
  resumeSpeech,
} from "../src/lib/readAloudEngine.ts";

test("language hints handle mixed books, short CJK text and broken metadata", () => {
  assert.equal(languageOf("Buku ini adalah cerita saya.", "en"), "id");
  assert.equal(languageOf("The child is reading a book.", "id"), "en");
  assert.equal(languageOf("語り"), "ja");
  assert.equal(languageOf("你好"), "zh");
  assert.equal(languageOf("안녕"), "ko");
  assert.equal(languageOf("كتاب"), "ar");
  assert.equal(languageOf("Résumé", "bad locale"), "id");
});
test("morphology suggests bases for a failed exact lookup", () => {
  assert.equal(baseForms("running")[0], "run");
  assert.ok(baseForms("libraries").includes("library"));
  assert.equal(baseForms("menyimpan")[0], "simpan");
  assert.deepEqual(baseForms("the book"), []);
  assert.deepEqual(baseForms("constructor"), []);
});
test("local packs take precedence, match longest phrase and count unknown terms", () => {
  const p = [
    ["red fox", "rubah merah"],
    ["book", "kitab"],
  ];
  const intoIndonesian = phrasebook(p, false);
  assert.deepEqual(intoIndonesian("Red fox, book!"), {
    matched: 2,
    missing: 0,
    text: "rubah merah, kitab!",
  });
  assert.equal(intoIndonesian("I read a book.").text, "saya membaca buku.");
  assert.equal(phrasebook(p, true)("Rubah merah!").text, "red fox!");
  assert.equal(intoIndonesian("The book Zyxwv").missing, 1);
  assert.equal(intoIndonesian("Zyxwv").matched, 0);
});
test("pauses, literal pronunciation rules and filtering preserve source text", () => {
  const segments = extractPlainTextReadAloudSegments(
    "Page 12\nYomiri, read this book.\nhttps://example.org/very/very/long/path/123456789",
    "bad locale",
  );
  const copy = JSON.stringify(segments);
  const plan = planSpeech(segments, {
    pronunciation: "Yomiri = Yo mi ri\nread = reed",
  });
  assert.deepEqual(
    plan.map((s) => s.spokenText),
    ["Yo mi ri,", "reed this book."],
  );
  assert.equal(plan[0].rawText, "Yomiri,");
  assert.ok(pauseAfter(plan[0]) < pauseAfter(plan[1]));
  assert.equal(pauseAfter(plan[1], false), 0);
  assert.equal(JSON.stringify(segments), copy);
  assert.ok(planSpeech(segments, { skip: false, pauses: false }).length >= 3);
});
test("resume respects the chapter and relocates only unique excerpts", () => {
  const plan = planSpeech(
    extractPlainTextReadAloudSegments("A book.\nAnother story.\nA book.", "en"),
  );
  const saved = { chapter: 4, index: 1, excerpt: "Another story." };
  assert.equal(resumeSpeech(plan, 4, saved), 1);
  assert.equal(resumeSpeech(plan, 3, saved), -1);
  assert.equal(resumeSpeech(plan, 4, { ...saved, index: 7 }), 1);
  assert.equal(resumeSpeech(plan, 4, { ...saved, excerpt: "A book." }), -1);
  assert.equal(
    resumeSpeech(plan, 4, { ...saved, excerpt: "Not in this book." }),
    -1,
  );
});
test("skip controls stay in range and faster speech reduces duration", () => {
  const plan = planSpeech(
    extractPlainTextReadAloudSegments("Hi.\nHello.\nHi.", "en"),
  );
  assert.equal(skipSpeech(plan, 0, 10, 1), 2);
  assert.equal(skipSpeech(plan, 2, -10, 1), 0);
  assert.ok(duration(plan[0], 2) < duration(plan[0], 1));
});

test("phrases support Unicode, apostrophes, punctuation and numbers inside paragraphs", () => {
  const tr = phrasebook(
    [
      ["café", "kedai"],
      ["don't panic", "jangan panik"],
      ["chapter 2", "bab kedua"],
      ["U.S.", "AS"],
    ],
    false,
  );
  assert.equal(
    tr("Cafe\u0301, don’t panic! Chapter 2 (U.S.)").text,
    "kedai, jangan panik! bab kedua (AS)",
  );
  assert.equal(tr("chapter 20").text, "bab 20");
});
test("phrases longer than twelve tokens work in context with no punctuation bridging", () => {
  const term =
    "one two three four five six seven eight nine ten eleven twelve thirteen";
  const tr = phrasebook(
    [
      [term, "panjang"],
      ["red fox", "rubah merah"],
    ],
    false,
  );
  assert.equal(tr("Book: " + term + "!").text, "buku: panjang!");
  assert.equal(tr("Red, fox.").matched, 0);
});
test("short phrases and inflections override unrelated book metadata", () => {
  assert.equal(languageOf("Selamat pagi", "en-US"), "id");
  assert.equal(languageOf("Good morning!", "id-ID"), "en");
  assert.equal(languageOf("libraries", "id"), "en");
  assert.equal(phrasebook([], true)("buku-buku").text, "book");
});

test("additional pairs guide direction and do not leak into a replacement pack", () => {
  const pack = createGlossary([
    ["otter", "berang-berang"],
    ["book", "kitab"],
  ]);
  assert.equal(pack.language("Berang-berang", "en"), "id");
  assert.equal(pack.language("otter", "id"), "en");
  assert.equal(pack.translator(true)("Berang-berang!").text, "otter!");
  assert.equal(pack.translator(false)("Book").text, "kitab");
  assert.equal(createGlossary([]).translator(false)("Book").text, "buku");
});

test("a full-size glossary resolves both directions and keeps original unknown text", () => {
  const entries = Array.from({ length: 30000 }, (_, i) => [
    "entry " + i,
    "entri " + i,
  ]);
  const glossary = createGlossary(entries);
  assert.deepEqual(glossary.translator(false)("Entry 29999 — ZXQ!"), {
    text: "entri 29999 — ZXQ!",
    matched: 1,
    missing: 1,
  });
  assert.equal(glossary.translator(true)("entri 29999").text, "entry 29999");
});

test("speech boundaries keep UTF-16 pairs intact and bound every clause", () => {
  const text = "a".repeat(179) + "📚" + "b".repeat(190);
  const parts = extractPlainTextReadAloudSegments(text, "en");
  assert.ok(
    parts.every((p) => p.rawText.isWellFormed() && p.rawText.length <= 180),
  );
  assert.equal(parts.map((s) => s.rawText).join(""), text);
});
test("literal pronunciation substitutions do not cascade or change the transcript", () => {
  const [item] = planSpeech(
    extractPlainTextReadAloudSegments("New York and York. Foo.", "en"),
    { pronunciation: "York = Y\nNew York = York\nY = why" },
  );
  assert.equal(item.spokenText, "York and Y.");
  assert.equal(item.rawText, "New York and York.");
});
test("broken imported speech preferences do not abort playback", () => {
  const src = extractPlainTextReadAloudSegments("One, two.", "en");
  assert.equal(planSpeech(src, { pronunciation: {} }).length, 2);
  assert.equal(skipSpeech(src, 0, 10, 1), 0);
  assert.equal(skipSpeech([], 0, 10, 1), -1);
  assert.ok(Number.isFinite(duration(src[0], NaN)));
});
test("read here matches the source when pronunciations replace selected terms", async () => {
  const { findInitialSegmentIndex } = await import(
    "../src/lib/readAloudEngine.ts"
  );
  const items = planSpeech(
    extractPlainTextReadAloudSegments("Prelude.\nHello Yomiri.\nEnd."),
    { pronunciation: "Yomiri = Yo mi ri" },
  );
  assert.equal(findInitialSegmentIndex(items, null, "Yomiri"), 1);
});

test("native queue respects UTF-8 bytes and absolute offsets, including the last sentence", async () => {
  const { speechBatch, speechExcerpt } = await import(
    "../src/lib/readAloudEngine.ts"
  );
  const items = Array(12001).fill({ spokenText: "hello" });
  assert.deepEqual(speechBatch(items, 0), { offset: 0, end: 12000 });
  assert.deepEqual(speechBatch(items, 12000), { offset: 12000, end: 12001 });
  const cjk = Array(4000).fill({ spokenText: "字".repeat(180) });
  assert.deepEqual(speechBatch(cjk, 1), { offset: 0, end: 3703 });
  assert.deepEqual(speechBatch(cjk, 3800), { offset: 3703, end: 4000 });
  assert.equal(speechExcerpt("z".repeat(119) + "📚").length, 119);
});
