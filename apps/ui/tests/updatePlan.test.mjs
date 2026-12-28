import assert from "node:assert/strict";
import test from "node:test";
import { canStage, releaseSummary, sessionForUpdate, updateFile } from "../src/lib/updatePlan.ts";
import { createProgressWriter } from "../src/lib/readingProgress.ts";
import { createActivityWriter } from "../src/lib/readingActivity.ts";

const setup = "Yomiri_0.4.2_x64-setup.exe";
const msi = "Yomiri_0.4.2_x64.msi";
const apk = "Yomiri_0.4.2_arm64.apk";
const release = {
  latest_version: "0.4.2",
  has_update: true,
  downloads: [setup, msi, apk, setup + ".sig"],
};

test("in-app updates require the exact version, platform and Windows signature", () => {
  assert.equal(updateFile("0.4.2", "exe"), setup);
  assert.equal(updateFile("0.4.2", "msi"), msi);
  assert.equal(updateFile("0.4.2", "apk"), apk);
  assert.ok(canStage(release, "exe"));
  assert.ok(canStage(release, "apk"));
  assert.ok(!canStage(release, "msi"));
  assert.ok(!canStage(release, ""));
  assert.ok(!canStage({ ...release, has_update: false }, "apk"));
  assert.ok(!canStage({ ...release, latest_version: "0.4.3" }, "exe"));
  assert.ok(!canStage({ ...release, downloads: [setup + ".sig"] }, "exe"));
});

test("show only this version's changes in the restart notice", () => {
  const body =
    "Setup\n## What's in v0.4.2\n### Reader\n**New** [item](https://example.org)\n[Privacy and permissions](x)";
  assert.equal(releaseSummary(body), "Reader\nNew item");
  assert.equal(releaseSummary("Simple release notes"), "Simple release notes");
  assert.equal(releaseSummary("a".repeat(5000)).length, 3600);
});

test("block restart until progress and reading activity can be saved", async () => {
  let full = true;
  const saves = [];
  const save = async (row) => {
    if (full) throw new Error("disk full");
    saves.push(row);
  };
  const progress = createProgressWriter(save, () => {});
  const activity = createActivityWriter(save);
  progress.schedule("A", () => ({ page: 49 }));
  await assert.rejects(progress.beforeUpdate());
  await assert.rejects(activity([{ id: "event" }], true));
  full = false;
  progress.schedule("A", () => ({ page: 50 }));
  await progress.beforeUpdate();
  await activity([], true);
  await progress.beforeUpdate();
  assert.deepEqual(saves, [{ page: 50 }, { id: "event" }]);
});

test("restore the last active book without reordering tabs or reintroducing a closed book", () => {
  const ids = ["a", "b", "c"];
  assert.deepEqual(sessionForUpdate(ids, "a"), { books: ids, activeBook: "a" });
  assert.equal(sessionForUpdate(ids, "removed").activeBook, null);
  const many = Array.from({ length: 40 }, (_, i) => String(i));
  const session = sessionForUpdate(many, "1");
  assert.equal(session.books.length, 32);
  assert.equal(session.books[0], "1");
  assert.equal(session.books.at(-1), "39");
  assert.equal(session.activeBook, "1");
});
