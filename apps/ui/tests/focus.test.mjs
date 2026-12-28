import test from "node:test";
import assert from "node:assert/strict";
import {
  focusMarks,
  focusSeconds,
  summarizeFocus,
} from "../src/lib/focusSession.ts";

const note = {
  id: "1",
  content_format: "text",
  note_content: "",
  quote_text: "sentence",
};
const run = {
  target: 300,
  baseline: 20,
  elapsed: 0,
  pages: 2,
  hidden: false,
  ...focusMarks([note]),
};

test("focus clock uses only active seconds and resumes from the saved tab baseline", () => {
  assert.equal(focusSeconds(run, 20), 0);
  assert.equal(focusSeconds(run, 120), 100);
  const resumed = { ...run, elapsed: 100, baseline: 0 };
  assert.equal(focusSeconds(resumed, 202), 300);
  assert.equal(focusSeconds({ ...resumed, target: 0 }, 301), 401);
});

test("focus summary separates newly annotated highlights and ignores ink and deletions", () => {
  const notes = [
    { ...note, note_content: "new comment" },
    { ...note, id: "2" },
    { ...note, id: "3", content_format: "ink_svg" },
    { ...note, id: "4", deleted_at: "2026-12-28" },
  ];
  assert.deepEqual(summarizeFocus(run, 321, notes), {
    seconds: 300,
    completed: true,
    pages: 2,
    notes: 1,
    highlights: 1,
  });
  assert.equal(
    summarizeFocus({ ...run, target: 0 }, 400, notes).completed,
    false,
  );
});
