import assert from "node:assert/strict";
import test from "node:test";
import { createProgressWriter } from "../src/lib/readingProgress.ts";
import { resumePageIndex } from "../src/lib/readerEngine.ts";

const viewport = {
  scrollLeft: 0,
  getBoundingClientRect: () => ({ left: 10, right: 510 }),
};
const anchor = (...pages) => ({
  getClientRects: () => pages.map((page) => ({
    width: 500, height: 200, left: 10 + 500 * page, right: 510 + 500 * page,
  })),
});

test("restore page 49 using the fresh layout, even without a usable XPath", () => {
  assert.equal(resumePageIndex(49, 80, anchor(48), viewport, 500, false), 48);
  assert.equal(resumePageIndex(49, 80, null, viewport, 500, false), 48);
  assert.equal(resumePageIndex(49, 80, anchor(), viewport, 500, false), 48);
  assert.equal(resumePageIndex(49, 22, null, viewport, 500, false), 21);
  assert.equal(resumePageIndex(0, 22, null, viewport, 500, false), 0);
});

test("keep the page inside a split paragraph, follow its new location after reflow", () => {
  assert.equal(resumePageIndex(49, 80, anchor(47, 48), viewport, 500, false), 48);
  assert.equal(resumePageIndex(49, 80, anchor(51), viewport, 500, false), 51);
  assert.equal(resumePageIndex(49, 80, anchor(-45), viewport, 500, true), 45);
});

test("closing before debounce takes the last snapshot before unmount, once per book", async () => {
  const saved = new Map();
  const writer = createProgressWriter(async p => saved.set(p.book_id, p.page), assert.fail);
  writer.schedule("A", () => assert.fail("obsolete snapshot"));
  let attached = true;
  writer.schedule("A", () => {
    assert.ok(attached);
    return { book_id: "A", page: 49 };
  });
  writer.schedule("B", () => ({ book_id: "B", page: 3 }));
  const closing = writer.flushAll();
  attached = false;
  await Promise.all([closing, writer.flush("A")]);
  assert.deepEqual([...saved], [["A", 49], ["B", 3]]);
});

test("window close waits for pending writes, including a move backwards", async () => {
  const saved = [];
  const first = Promise.withResolvers();
  const writer = createProgressWriter(async p => {
    if (p.page === 50) await first.promise;
    saved.push(p.page);
  }, assert.fail);
  writer.schedule("A", () => ({ page: 50 }));
  void writer.flush("A");
  writer.schedule("A", () => ({ page: 49 }));
  void writer.flush("A");
  const closing = writer.flushAll();
  assert.deepEqual(saved, []);
  first.resolve();
  await closing;
  assert.deepEqual(saved, [50, 49]);
});
