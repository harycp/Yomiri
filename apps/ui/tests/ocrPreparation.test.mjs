import test from "node:test";
import assert from "node:assert/strict";
import {
  pageRange,
  cleanScan,
  estimateRotation,
  rotationGeometry,
  restoreBoxes,
  recognitionScore,
  betterScan,
  regionText,
  validateScanImage,
  runScanBatch,
} from "../src/lib/ocrPreparation.ts";

test("inclusive scan ranges use zero-based indices and resume only missing pages", () => {
  assert.deepEqual(pageRange(2, 6, 6, [1, 2, 4]), [3, 5]);
  assert.deepEqual(pageRange(1, 1, 1, [0]), []);
  for (const pair of [
    [0, 4],
    [2, 1],
    [1, 7],
    [2.2, 4],
    [1, NaN],
  ])
    assert.equal(pageRange(...pair, 6, []), null);
  assert.equal(pageRange(1, 100001, 100001, []), null);
});

test("isolated dots vanish while adjacent dark strokes survive uneven lighting", () => {
  const data = new Uint8ClampedArray(64 * 8 * 4).fill(255);
  for (let y = 0; y < 8; y++)
    for (let x = 0; x < 32; x++)
      data.fill(165, 4 * (64 * y + x), 4 * (64 * y + x) + 3);
  const ink = (i) => data.fill(10, 4 * i, 4 * i + 3);
  ink(65);
  ink(140);
  ink(141);
  cleanScan(data, 64, 8);
  assert.equal(data[4 * 65], 255);
  assert.equal(data[4 * 79], 255);
  assert.equal(data[4 * 140], 0);
  assert.equal(data[4 * 141], 0);
});

test("automatic projection distinguishes tilted and sideways text from a blank page", () => {
  const n = 200,
    data = new Uint8ClampedArray(n * n * 4).fill(255);
  assert.equal(estimateRotation(data, n, n, true), 0);
  for (let x = 10; x < 190; x++)
    for (let y = 12; y < 180; y += 16) {
      const i =
        4 * (x + (y + Math.round(x * Math.tan((3 * Math.PI) / 180))) * n);
      data.fill(0, i, i + 3);
    }
  assert.ok(Math.abs(estimateRotation(data, n, n, true) + 3) <= 0.5);
  data.fill(255);
  for (let x = 12; x < 180; x += 16)
    for (let y = 10; y < 190; y++) {
      const i = 4 * (x + y * n);
      data.fill(0, i, i + 3);
    }
  assert.equal(estimateRotation(data, n, n, true), 90);
});

test("rotated boxes always use original page coordinates before search and overlays", () => {
  for (const [degrees, box] of [
    [0, [10, 20, 30, 10]],
    [90, [50, 10, 10, 30]],
    [180, [60, 50, 30, 10]],
    [270, [20, 60, 10, 30]],
  ]) {
    const g = rotationGeometry(100, 80, degrees);
    const tsv = [
      [1, 1, 0, 0, 0, 0, 0, 0, g.w, g.h, -1, ""],
      [5, 1, 1, 1, 1, 1, ...box, 86, "Buku"],
    ]
      .map((r) => r.join("\t"))
      .join("\n");
    const rows = restoreBoxes(tsv, g)
      .split("\n")
      .map((r) => r.split("\t").slice(6, 10).map(Number));
    assert.deepEqual(rows, [
      [0, 0, 100, 80],
      [10, 20, 30, 10],
    ]);
    assert.equal(recognitionScore(tsv), 86);
  }
  assert.equal(recognitionScore(""), 0);
});

test("bad recognition values cannot win orientation scoring", () => {
  const row = (conf, text) =>
    [5, 1, 1, 1, 1, 1, 5, 10, 50, 20, conf, text].join("\t");
  for (const value of ["Infinity", "NaN", "x", 120, -15]) {
    assert.equal(
      recognitionScore(row(value, "noise") + "\n" + row(82, "Buku")),
      82,
    );
  }
  assert.equal(recognitionScore(row(99, "���")), 0);
});
test("restoring geometry refuses malformed and out-of-frame words", () => {
  const raw = [
    "1\t1\t0\t0\t0\t0\t0\t0\t100\t80\t-1\t",
    "5\t1\t1\t1\t1\t1\t96\t20\t10\t12\t90\toverflow",
    "5\t1\t1\t1\t1\t1\t\t20\t10\t12\t90\tmissing",
    "5\t1\t1\t1\t1\t1\t10\t20\t10\t12\t90\tBuku",
  ].join("\n");
  const restored = restoreBoxes(raw, rotationGeometry(100, 80, 0));
  assert.doesNotMatch(restored, /overflow|missing/);
  assert.match(restored, /Buku/);
});

function token(value, conf = 90, line = 1) {
  return [5, 1, 1, 1, line, 1, 3, 4, 22, 11, conf, value].join("\t");
}
test("rotation comparison rewards coverage and rejects isolated lucky guesses", () => {
  const original = token("Perpustakaan", 52) + "\n" + token("pengetahuan", 54);
  assert.equal(betterScan(original, token("I", 99)), false);
  assert.equal(betterScan(original, token("Buku perpustakaan", 89)), true);
  assert.equal(betterScan("", token("noise", 11)), false);
  assert.equal(betterScan(token("A", 61), token("Perpustakaan", 60)), true);
  assert.equal(betterScan(original, token("ABCDEFGHI", 57)), false);
});
test("region copying preserves line breaks, CJK runs and Latin word spacing", () => {
  const rows = [
    token("日"),
    token("本"),
    token("Buku", 95, 2),
    token("baru", 95, 2),
  ];
  assert.equal(regionText(rows.join("\n")), "日本\nBuku baru");
});
test("PNG dimensions are bounded before decoding, including for views into larger buffers", () => {
  const data = new Uint8Array(56).subarray(3);
  data.set([137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82]);
  const v = new DataView(data.buffer, data.byteOffset);
  for (const [w, h] of [
    [0, 1200],
    [1200, 0],
    [80000, 100],
    [2600, 2600],
  ]) {
    v.setUint32(16, w);
    v.setUint32(20, h);
    assert.throws(() => validateScanImage(data), RangeError);
  }
  v.setUint32(16, 2400);
  v.setUint32(20, 2400);
  validateScanImage(data);
  data[15] = 0;
  assert.throws(() => validateScanImage(data), RangeError);
  assert.throws(() => validateScanImage(data.slice(0, 24)), RangeError);
});
test("illustrated pages do not stop the scan and failures are counted consecutively", async () => {
  const progress = [];
  const result = await runScanBatch(
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
    new AbortController().signal,
    () => undefined,
    async (i) => {
      if ([3, 4, 6, 7, 8].includes(i)) throw Error();
      return { plainText: i < 3 ? "" : "Hello" };
    },
    (n) => progress.push(n),
  );
  assert.deepEqual(result, {
    completed: [5],
    empty: [1, 2, 3],
    failed: [4, 5, 7, 8, 9],
    stopped: true,
  });
  assert.deepEqual(progress, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
});
test("pause then cancel stops before the next page without reporting an error", async () => {
  const controller = new AbortController(),
    scanned = [];
  let resume;
  const deferred = new Promise((done) => (resume = done));
  const job = runScanBatch(
    [1, 2],
    controller.signal,
    () => (scanned.length ? deferred : undefined),
    async (i) => {
      scanned.push(i);
      return { plainText: "ok" };
    },
    () => {},
  );
  await new Promise((r) => setTimeout(r, 5));
  assert.deepEqual(scanned, [1]);
  controller.abort();
  resume();
  const result = await job;
  assert.deepEqual(scanned, [1]);
  assert.deepEqual(result.completed, [1]);
  assert.deepEqual(result.failed, []);
});
test("cancelling the current recognition does not count it as a failed page", async () => {
  const controller = new AbortController();
  const result = await runScanBatch(
    [2, 3],
    controller.signal,
    () => undefined,
    async () => {
      controller.abort();
      controller.signal.throwIfAborted();
    },
    () => assert.fail("progress"),
  );
  assert.deepEqual(result, {
    completed: [],
    failed: [],
    empty: [],
    stopped: false,
  });
});
