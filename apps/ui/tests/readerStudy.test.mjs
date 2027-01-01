import test from "node:test";
import assert from "node:assert/strict";
import {
  combineBatches,
  recallExercises,
  earlierNote,
  studyRange,
  previewStudy,
} from "../src/lib/readerStudy.ts";

test("one-based ranges never cross the zero-based protected fence", () => {
  assert.deepEqual(studyRange("", "", 14, 3), { start: 0, through: 3 });
  assert.deepEqual(studyRange("4", "12", 14, null), { start: 3, through: 11 });
  for (const [a, b] of [
    ["2", "1"],
    ["0", "1"],
    ["1", "15"],
    ["1.3", ""],
    ["x", ""],
  ])
    assert.equal(studyRange(a, b, 14, null), null);
  const r = studyRange("6", "7", 14, 2);
  assert.ok(r.start > r.through);
});

test("preview exposes only the supplied prefix, literal special characters and only digital text", () => {
  const req = {
    prefix: "Arthur [1]. Arthur [1].",
    query: "[1]",
    source: "text",
    start: 0,
    through: 5,
    fence: 5,
  };
  const b = previewStudy(req);
  assert.deepEqual(b.counts, { 5: 2 });
  assert.equal(b.hits[1].occurrence_in_section, 1);
  for (const change of [
    { query: "secret" },
    { through: 4 },
    { source: "notes" },
    { build: true },
  ])
    assert.deepEqual(previewStudy({ ...req, ...change }).hits, []);
});

test("bounded result lists preserve global counts and highest ranked later chapters", () => {
  const batch = (i, score) => ({
    counts: { [i]: 160 },
    next: i + 1,
    skipped: i,
    hits: Array.from({ length: 160 }, (_, j) => ({
      score,
      section_index: i,
      snippet: "line " + j,
    })),
  });
  const data = combineBatches(batch(0, 1), batch(1, 45), true);
  assert.equal(data.hits.length, 40);
  assert.equal(data.hits[0].score, 45);
  assert.equal(data.skipped, 1);
  assert.equal(data.next, 2);
  assert.equal(data.counts[0] + data.counts[1], 320);
  assert.equal(
    combineBatches(batch(0, 1), batch(1, 45), false).hits.length,
    240,
  );
});

test("same-section highlights require a verified quote entirely behind the fence", () => {
  const note = {
    chapter_index: 1,
    quote_text: "laut",
    range_json: JSON.stringify({
      text_position: { start: 3, end: 7 },
      text_quote: { exact: "laut" },
    }),
  };
  assert.ok(earlierNote(note, 1, "Di laut"));
  assert.ok(!earlierNote(note, 1, "Di lau"));
  assert.ok(!earlierNote(note, 1, "Di kota laut"));
  assert.ok(!earlierNote({ ...note, range_json: "{" }, 1, "Di laut"));
  assert.ok(!earlierNote({ ...note, deleted_at: "date" }, 2, ""));
  assert.ok(!earlierNote(note, 0, "Di laut"));
  assert.ok(earlierNote(note, 2, ""));
});

test("assistant keeps one strongest citation per passage and distinct chapters", () => {
  const b = (section_index, score, snippet) => ({
    hits: [{ score, section_index, snippet }],
    counts: {},
    next: 2,
    skipped: 0,
  });
  const same = combineBatches(
    b(0, 2, "Air laut."),
    b(0, 23, " air  LAUT. "),
    true,
  );
  assert.deepEqual(
    same.hits.map((h) => h.score),
    [23],
  );
  assert.equal(
    combineBatches(same, b(1, 10, "Air laut."), true).hits.length,
    2,
  );
  assert.equal(combineBatches(same, same, false).hits.length, 2);
});
test("recall answers require whole source terms and retain the exact anchor", () => {
  const a = { text: "Benda cair.", occurrence_in_section: 0 },
    b = { text: "AIR laut.", occurrence_in_section: 2 };
  assert.deepEqual(
    recallExercises({ terms: ["air", "hilang", "cair"], sentences: [a, b] }),
    [
      { term: "air", answers: [b] },
      { term: "cair", answers: [a] },
    ],
  );
  assert.deepEqual(recallExercises({ terms: ["air"], sentences: [a] }), []);
});
