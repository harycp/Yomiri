import test from "node:test";
import assert from "node:assert/strict";
import { ActivityClock, createActivityWriter } from "../src/lib/readingActivity.ts";

const base = new Date(2026, 11, 28, 12).getTime();
function start(at = base) {
  const clock = new ActivityClock("book", at);
  clock.setMode("reading", at);
  return clock;
}
function advance(clock, seconds, at = base) {
  for (let i = 1; i <= seconds; i++) clock.tick(at + i * 1000);
}

test("foreground time excludes lock, background, long timer gaps and paused controls", () => {
  const c = start();
  c.setMode("paused", base + 1250);
  c.tick(base + 60_000);
  c.setMode("reading", base + 60_000);
  c.tick(base + 61_100);
  c.tick(base + 190_000);
  assert.equal(c.readingMs, 2350);
  assert.deepEqual(c.drain().map(r => r.reading_ms), [1250, 1100]);
  assert.deepEqual(c.drain(), []);
});

test("separates annotations and listening, counts automatic reading past idle", () => {
  const c = start();
  c.setPosition(20);
  c.setMode("study", base + 2000);
  c.setMode("listening", base + 3500);
  c.setMode("automatic", base + 5000);
  advance(c, 120, base + 5000);
  c.setPosition(35);
  const [r] = c.drain();
  assert.equal(r.study_ms, 1500);
  assert.equal(r.listening_ms, 1500);
  assert.equal(r.reading_ms, 122_000);
  assert.equal(r.start_percentage, 20);
  assert.equal(r.end_percentage, 35);
});

test("idle adapts to deliberate page turns within bounds, and excludes unattended time", () => {
  const c = start();
  advance(c, 170);
  assert.equal(c.readingMs, 90_000);
  c.pageTurn(base + 170_000);
  assert.ok(c.idleMs > 170_000 && c.idleMs <= 300_000);
  advance(c, 170, base + 170_000);
  assert.equal(c.readingMs, 260_000);
  c.pageTurn(base + 340_000);
  const learned = c.idleMs;
  c.pageTurn(base + 341_000);
  assert.equal(c.idleMs, learned);
});

test("a tick crossing local midnight splits milliseconds without inventing a session date", () => {
  const midnight = new Date(2027, 0, 1).getTime();
  const c = start(midnight - 360);
  c.tick(midnight + 640);
  const [a, b] = c.drain();
  assert.equal(a.date_ymd, "2026-12-31");
  assert.equal(b.date_ymd, "2027-01-01");
  assert.notEqual(a.id, b.id);
  assert.equal(a.reading_ms, 360);
  assert.equal(b.reading_ms, 640);
});

test("retry uses the original id and cumulative total even across a tab switch", async () => {
  const c = start();
  const calls = [];
  const write = createActivityWriter(async row => {
    calls.push(row);
    if (calls.length < 3) throw Error("temporary failure");
  });
  c.tick(base + 1000);
  await write(c.drain());
  c.tick(base + 2000);
  await write(c.drain());
  await write([]);
  await write([]);
  assert.deepEqual(calls.map(r => r.reading_ms), [1000, 2000, 2000]);
  assert.equal(new Set(calls.map(r => r.id)).size, 1);
});

test("a layout change, a large jump or rereading invalidates only the finish estimate", () => {
  for (const change of [c => c.setLayout("other"), c => c.setPosition(50), c => c.setPosition(1)]) {
    const c = start();
    c.setLayout("text");
    c.setPosition(10);
    advance(c, 31);
    c.setPosition(11);
    assert.equal(c.drain()[0].layout, "text");
    change(c);
    advance(c, 1, base + 31000);
    const [latest] = c.drain();
    assert.equal(latest.layout, "");
    assert.equal(latest.reading_ms, 32000);
  }
});
