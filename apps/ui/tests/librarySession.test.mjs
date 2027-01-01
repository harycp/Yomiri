import assert from "node:assert/strict";
import test from "node:test";
import { createLibrarySession } from "../src/lib/librarySession.ts";
import { createProgressWriter } from "../src/lib/readingProgress.ts";
import { createInkWriter } from "../src/lib/pdfInkWrites.ts";
import { createPreferenceWriter } from "../src/lib/readerPreferenceWriter.ts";

const yes = () => true;
const saved = async () => {};
const ignore = () => {};

for (const restoredBook of ["A", "B"]) {
  test(`failed position and ink deletion cannot reach restored book ${restoredBook}`, async () => {
    const session = createLibrarySession();
    let full = true;
    let db = { id: "A", page: 1, ink: ["old"] };
    const progress = createProgressWriter(async (row) => {
      if (full) throw Error("full");
      db.page = row.page;
    }, ignore);
    const ink = createInkWriter(async (row) => {
      if (full) throw Error("full");
      db.ink = row.items;
    }, ignore);
    progress.schedule("A", () => ({ page: 50 }));
    ink.schedule("A", 0, []);
    await Promise.all([progress.flush("A"), ink.flush("A", 0)]);
    const save = async () => {
      const results = await Promise.allSettled([
        progress.beforeUpdate(),
        ink.flushAll(true),
      ]);
      if (results.some((x) => x.status === "rejected")) throw Error("unsaved");
    };
    let reloads = 0;
    const restore = () =>
      session.restore(
        yes,
        save,
        async () => {
          assert.deepEqual(db, { id: "A", page: 50, ink: [] });
          db = { id: restoredBook, page: 12, ink: ["restored"] };
          return true;
        },
        () => reloads++,
      );
    assert.equal(await restore(), "unsaved");
    assert.equal(reloads, 0);
    assert.equal(session.busy(), false);
    full = false;
    assert.equal(await restore(), "restored");
    assert.equal(reloads, 1);
    await save();
    await assert.rejects(
      session.command(async () => {
        db.page = 50;
      }),
      /library_replacing/,
    );
    assert.deepEqual(db, { id: restoredBook, page: 12, ink: ["restored"] });
  });
}

test("a pending IPC or a task started during the save blocks replacement", async () => {
  const session = createLibrarySession();
  const send = Promise.withResolvers();
  const running = session.command(() => send.promise);
  assert.equal(
    await session.restore(yes, saved, assert.fail, assert.fail),
    "busy",
  );
  send.resolve();
  await running;
  let idle = true;
  assert.equal(
    await session.restore(
      () => idle,
      async () => {
        idle = false;
      },
      assert.fail,
      assert.fail,
    ),
    "busy",
  );
  assert.equal(session.busy(), false);
});

test("picker cancellation and failed restore reopen the original session", async () => {
  const session = createLibrarySession();
  const events = [];
  const unsubscribe = session.subscribe(() => events.push(session.busy()));
  const picker = Promise.withResolvers();
  const started = Promise.withResolvers();
  const first = session.restore(
    yes,
    saved,
    () => {
      started.resolve();
      return picker.promise;
    },
    assert.fail,
  );
  await started.promise;
  assert.equal(
    await session.restore(yes, saved, assert.fail, assert.fail),
    "busy",
  );
  await assert.rejects(session.command(assert.fail), /library_replacing/);
  picker.resolve(false);
  assert.equal(await first, "cancelled");
  assert.equal(await session.command(async () => 9), 9);
  await assert.rejects(
    session.restore(
      yes,
      saved,
      async () => {
        throw Error("bad zip");
      },
      assert.fail,
    ),
    /bad zip/,
  );
  unsubscribe();
  assert.equal(events.at(-1), false);
  assert.equal(await session.command(async () => 10), 10);
});

test("a failed preference write rolls back and blocks the current restore", async () => {
  const session = createLibrarySession();
  const disk = Promise.withResolvers();
  const writer = createPreferenceWriter(() => disk.promise);
  let current = "new";
  const writing = writer.write("global", "old", current, (value) => {
    current = value;
  });
  const restoring = session.restore(
    yes,
    writer.flushAll,
    assert.fail,
    assert.fail,
  );
  disk.reject(Error("full"));
  assert.equal(await restoring, "unsaved");
  assert.equal(await writing, false);
  assert.equal(current, "old");
  assert.equal(session.busy(), false);
});

test("once the host commits, a reload error must never reopen the stale session", async () => {
  const session = createLibrarySession();
  const result = await session.restore(
    yes,
    saved,
    async () => true,
    () => {
      throw Error("reload");
    },
  );
  assert.equal(result, "restored");
  assert.equal(session.currentPhase(), "reloading");
  assert.equal(session.busy(), true);
  await assert.rejects(session.command(assert.fail), /library_replacing/);
});

test("close and restore exclude each other even while writes are still draining", async () => {
  const session = createLibrarySession();
  const release = Promise.withResolvers();
  const closing = session.allowClose(() => release.promise, assert.fail);
  assert.equal(
    await session.restore(yes, saved, assert.fail, assert.fail),
    "busy",
  );
  assert.equal(await session.allowClose(assert.fail, assert.fail), false);
  release.resolve();
  assert.equal(await closing, true);
  const fail = async () => {
    throw Error("full");
  };
  assert.equal(await session.allowClose(fail, () => false), false);
  assert.equal(await session.allowClose(fail, yes), true);
  const picker = Promise.withResolvers();
  const restore = session.restore(
    yes,
    saved,
    () => picker.promise,
    assert.fail,
  );
  assert.equal(await session.allowClose(assert.fail, assert.fail), false);
  picker.resolve(false);
  assert.equal(await restore, "cancelled");
  assert.equal(await session.allowClose(saved, assert.fail), true);
});
