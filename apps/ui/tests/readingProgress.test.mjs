import assert from "node:assert/strict";
import test from "node:test";
import { createProgressWriter } from "../src/lib/readingProgress.ts";
import { resumePageIndex } from "../src/lib/readerEngine.ts";

const viewport = {
  scrollLeft: 0,
  getBoundingClientRect: () => ({ left: 10, right: 510 }),
};
const anchor = (...pages) => ({
  getClientRects: () =>
    pages.map((page) => ({
      width: 500,
      height: 200,
      left: 10 + 500 * page,
      right: 510 + 500 * page,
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
  assert.equal(
    resumePageIndex(49, 80, anchor(47, 48), viewport, 500, false),
    48,
  );
  assert.equal(resumePageIndex(49, 80, anchor(51), viewport, 500, false), 51);
  assert.equal(resumePageIndex(49, 80, anchor(-45), viewport, 500, true), 45);
});

test("closing before debounce takes the last snapshot before unmount, once per book", async () => {
  const saved = new Map();
  const writer = createProgressWriter(
    async (p) => saved.set(p.book_id, p.page),
    assert.fail,
  );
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
  assert.deepEqual(
    [...saved],
    [
      ["A", 49],
      ["B", 3],
    ],
  );
});

test("window close waits for pending writes, including a move backwards", async () => {
  const saved = [];
  const first = Promise.withResolvers();
  const writer = createProgressWriter(async (p) => {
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

for (const [earlier, latest] of [
  [48, 49],
  [49, 12],
]) {
  test(
    `retry stays ordered when moving from ${earlier} to ${latest}`,
    { timeout: 2000 },
    async () => {
      const started = Promise.withResolvers(),
        release = Promise.withResolvers();
      const calls = [],
        saved = [];
      const writer = createProgressWriter(
        async ({ page }) => {
          calls.push(page);
          if (calls.length === 1) throw Error("disk full");
          if (calls.length === 2) {
            started.resolve();
            await release.promise;
          }
          saved.push(page);
        },
        () => {},
      );
      writer.schedule("a", () => ({ page: earlier }));
      await writer.flush("a");
      const closing = writer.beforeUpdate();
      await started.promise;
      writer.schedule("a", () => ({ page: latest }));
      const next = writer.flush("a");
      await Promise.resolve();
      release.resolve();
      await Promise.all([closing, next]);
      assert.deepEqual(saved, [earlier, latest]);
      assert.deepEqual(calls, [earlier, earlier, latest]);
    },
  );
}

test("strict flush also captures a newly debounced snapshot and waits for all books", async () => {
  const start = Promise.withResolvers(),
    release = Promise.withResolvers();
  const saved = [];
  const writer = createProgressWriter(async (row) => {
    if (row.page === 3) {
      start.resolve();
      await release.promise;
    }
    saved.push(row.page);
  }, assert.fail);
  writer.schedule("book", () => ({ page: 3 }));
  const flush = writer.beforeUpdate();
  await start.promise;
  writer.schedule("book", () => ({ page: 8 }));
  writer.schedule("other", () => ({ page: 12 }));
  release.resolve();
  await flush;
  assert.deepEqual(
    saved.sort((a, b) => a - b),
    [3, 8, 12],
  );
});

test("a failed retry cannot strand a new position and simultaneous barriers retry only once", async () => {
  const start = Promise.withResolvers(),
    release = Promise.withResolvers();
  let attempts = 0;
  const saved = [];
  const writer = createProgressWriter(
    async (row) => {
      attempts++;
      if (attempts === 1) throw Error("full");
      if (attempts === 2) {
        start.resolve();
        await release.promise;
        throw Error("full");
      }
      saved.push(row.page);
    },
    () => {},
  );
  writer.schedule("book", () => ({ page: 7 }));
  await writer.flush("book");
  const first = writer.beforeUpdate();
  await start.promise;
  const second = writer.beforeUpdate();
  writer.schedule("book", () => ({ page: 1 }));
  release.resolve();
  await Promise.all([first, second]);
  await writer.beforeUpdate();
  assert.equal(attempts, 3);
  assert.deepEqual(saved, [1]);
});
