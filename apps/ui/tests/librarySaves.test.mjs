import assert from "node:assert/strict";
import test from "node:test";
import { coordinateSaves } from "../src/lib/librarySaves.ts";
import { createLibrarySession } from "../src/lib/librarySession.ts";

test("background flush captures before teardown and skips strict-only saves", async () => {
  const calls = [];
  const { flushBackgroundChanges } = coordinateSaves([
    {
      save: assert.fail,
      background: async () => {
        calls.push("position");
      },
    },
    { save: assert.fail },
    {
      save: assert.fail,
      background: async () => {
        throw Error("offline");
      },
    },
    {
      save: assert.fail,
      background: async () => {
        calls.push("draft");
      },
    },
  ]);
  const flushing = flushBackgroundChanges();
  assert.deepEqual(calls, ["position", "draft"]);
  await flushing;
});

test("a synchronous capture failure still waits for all writers and blocks restore", async () => {
  const slow = Promise.withResolvers();
  const session = createLibrarySession();
  let started = false;
  const { saveLibraryChanges } = coordinateSaves([
    {
      save: () => {
        throw Error("measurement failed");
      },
    },
    {
      save: () => {
        started = true;
        return slow.promise;
      },
    },
  ]);
  const restore = session.restore(
    () => true,
    saveLibraryChanges,
    assert.fail,
    assert.fail,
  );
  assert.equal(started, true);
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(session.busy(), true);
  slow.resolve();
  assert.equal(await restore, "unsaved");
  assert.equal(session.busy(), false);
});

test("an edit during another queue's save blocks close until saved", async () => {
  const slow = Promise.withResolvers();
  let dirty = false;
  const { saveLibraryChanges } = coordinateSaves([
    {
      save: async () => {
        dirty = false;
      },
      pending: () => dirty,
    },
    { save: () => slow.promise },
  ]);
  const session = createLibrarySession();
  const closing = session.allowClose(saveLibraryChanges, () => false);
  dirty = true;
  slow.resolve();
  assert.equal(await closing, false);
  assert.equal(await session.allowClose(saveLibraryChanges, assert.fail), true);
});
