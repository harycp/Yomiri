import test from "node:test";
import assert from "node:assert/strict";
import { createInkWriter } from "../src/lib/pdfInkWrites.ts";
import {
  pdfSurface,
  pdfFitScale,
  pdfLookahead,
  pdfScrollLayout,
  onReaderIdle,
  releaseIdleResources,
} from "../src/lib/pdfRetention.ts";

test("very large pages respect the side and area budgets without changing CSS coordinates", () => {
  for (const limit of [1_000_000, 3_000_000, 4_000_000, 6_000_000]) {
    for (const [w, h] of [
      [10000, 500],
      [500, 50000],
      [2048, 4096],
      [450.1, 715.6],
      [1, 1],
    ]) {
      const surface = pdfSurface(w, h, 4, limit);
      assert.ok(surface.width <= 4096 && surface.height <= 4096);
      assert.ok(surface.width * surface.height <= limit);
      assert.equal(Math.round(w * surface.x), surface.width);
      assert.equal(Math.round(h * surface.y), surface.height);
    }
  }
  for (const n of [0, -2, Infinity, NaN, Number.MAX_VALUE])
    assert.equal(pdfSurface(500, n, 2), null);
});

test("mixed page sizes preserve offsets and the virtual window remains bounded", () => {
  const count = 100_000;
  const layout = pdfScrollLayout(count, 800);
  assert.equal(layout.measure(-1, 400), false);
  assert.equal(layout.measure(1, Infinity), false);
  assert.equal(layout.measure(count, 10), false);
  const sizes = new Map([
    [0, 600],
    [22, 375],
    [48, 920],
    [50000, 20],
    [99999, 160],
  ]);
  for (const [index, height] of sizes) {
    assert.equal(layout.measure(index, 50), true);
    assert.equal(layout.measure(index, height), true);
    assert.equal(layout.measure(index, height), false);
  }
  for (const page of [0, 1, 22, 23, 48, 99999, 489, 50000, 1]) {
    let y = page * 816;
    for (const [index, height] of sizes) if (index < page) y += height - 800;
    assert.equal(layout.top(page), y);
    assert.equal(layout.pageAt(y), page);
    if (page) assert.equal(layout.pageAt(y - 1), page - 1);
    for (const viewport of [390, 820, 100000]) {
      const { before, pages, after } = layout.windowAt(page, viewport);
      assert.ok(pages.includes(page) && pages.length <= 12);
      assert.equal(
        before +
          after +
          pages.reduce((a, i) => a + (sizes.get(i) ?? 800) + 16, 0),
        layout.top(count),
      );
    }
  }
  assert.deepEqual(pdfScrollLayout(0, 0).windowAt(0, 900).pages, []);
});

test("idle handlers are removable", () => {
  let runs = 0;
  const off = onReaderIdle(() => runs++);
  releaseIdleResources();
  off();
  releaseIdleResources();
  assert.equal(runs, 1);
});

test("an immediate clear supersedes a debounced edit", async () => {
  const writes = [];
  const writer = createInkWriter(
    async (p) => writes.push(p.items),
    assert.fail,
  );
  writer.schedule("book", 48, [{ id: "first" }]);
  writer.schedule("book", 48, []);
  await writer.flushAll(true);
  assert.deepEqual(writes, [[]]);
});

test("a clear waits behind an in-flight save and reopening waits for both", async () => {
  const writes = [];
  const pending = Promise.withResolvers();
  const writer = createInkWriter(async (p) => {
    writes.push([p.book_id, p.page_index, p.items.length]);
    if (writes.length === 1) await pending.promise;
  }, assert.fail);
  writer.schedule("a", 48, [{}]);
  const close = writer.flush("a", 48);
  await Promise.resolve();
  writer.schedule("a", 48, [{}, {}]);
  writer.schedule("a", 48, []);
  let done = false;
  const open = writer.flush("a", 48).then((p) => {
    done = true;
    assert.equal(p, undefined);
  });
  writer.schedule("b", 48, [{}]);
  await writer.flush("b", 48);
  assert.equal(done, false);
  assert.deepEqual(writes, [
    ["a", 48, 1],
    ["b", 48, 1],
  ]);
  pending.resolve();
  await Promise.all([open, close]);
  assert.deepEqual(writes.at(-1), ["a", 48, 0]);
  assert.equal(writes.length, 3);
});

test("failed ink writes remain recoverable and block install until acknowledged", async () => {
  let blocked = true,
    errors = 0;
  const writes = [];
  const writer = createInkWriter(
    async (page) => {
      if (blocked) throw Error("disk full");
      writes.push(page.items);
    },
    () => errors++,
  );
  writer.schedule("a", 0, [{ id: "stroke" }]);
  await assert.rejects(writer.flushAll(true), /ink_pending/);
  assert.deepEqual((await writer.flush("a", 0)).items, [{ id: "stroke" }]);
  assert.equal(errors, 2);
  blocked = false;
  await writer.flushAll(true);
  assert.deepEqual(writes, [[{ id: "stroke" }]]);
  assert.equal(await writer.flush("a", 0), undefined);
});

test("flush collects input from mounted pages before checking for pending writes", async () => {
  const pages = [];
  const writer = createInkWriter(async (page) => pages.push(page), assert.fail);
  const unregister = writer.onFlush(() =>
    writer.schedule("book", 48, [{ id: "last stroke" }]),
  );
  await writer.flushAll(true);
  unregister();
  await writer.flushAll(true);
  assert.equal(pages.length, 1);
  assert.deepEqual(pages[0].items, [{ id: "last stroke" }]);
});

test("PDF fitting uses the destination aspect ratio and bounded zoom", () => {
  assert.equal(pdfFitScale(600, 800, 342), 0.57);
  assert.ok(Math.abs(pdfFitScale(800, 600, 342) * 800 - 342) < 1);
  assert.equal(pdfFitScale(600, 800, 342, 200), 0.25);
  assert.equal(pdfFitScale(10, 10, 800), 2.6);
});

test("page lookahead follows adjacent turns and respects bounds, memory and retention", () => {
  assert.deepEqual(pdfLookahead(0, 1, 5, 8, 2), [2, 3]);
  assert.deepEqual(pdfLookahead(3, 2, 5, 8, 2), [1, 0]);
  assert.deepEqual(pdfLookahead(2, 3, 5, 8, 2), [4]);
  assert.deepEqual(pdfLookahead(3, 4, 5, 8, 2), []);
  assert.deepEqual(pdfLookahead(1, 0, 5, 8, 2), []);
  assert.deepEqual(pdfLookahead(0, 3, 5, 8, 2), []);
  assert.deepEqual(pdfLookahead(0, 1, 5, 8, 0), []);
  assert.deepEqual(pdfLookahead(0, 1, 5, 2, 2), []);
  assert.deepEqual(pdfLookahead(0, 1, 5, undefined, 2), [2]);
  assert.deepEqual(pdfLookahead(0, 1, 5, 8, 1), [2]);
});
