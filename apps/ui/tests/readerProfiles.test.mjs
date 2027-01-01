import test from "node:test";
import assert from "node:assert/strict";
import {
  captureProfile,
  snapshotProfile,
  validProfileName,
  spreadEnabled,
  effectiveTypography,
  isNight,
  mergeStyle,
  pageMotion,
  patchForFormat,
  tapAction,
} from "../src/lib/readerProfiles.ts";

const globalStyle = {
  font_size_px: 18,
  reader_options: {
    swipe: true,
    measure: 880,
    wordSpace: 1,
    formats: { pdf: { font_size_px: 20, reader_options: { measure: 760 } } },
    profiles: { custom: { font_size_px: 15 } },
  },
};

test("book > format > global, preserving unrelated preferences and PDF mode", () => {
  const book = mergeStyle(
    { pdf_adaptive: true, font_size_px: 22 },
    { reader_options: { wordSpace: 2 } },
  );
  const value = effectiveTypography(globalStyle, "pdf", book);
  assert.equal(value.font_size_px, 22);
  assert.equal(value.pdf_adaptive, true);
  assert.equal(value.reader_options.measure, 760);
  assert.equal(value.reader_options.wordSpace, 2);
  assert.equal(value.reader_options.swipe, true);
  assert.equal(effectiveTypography(globalStyle, "pdf").font_size_px, 20);
  assert.equal(effectiveTypography(globalStyle, "epub").font_size_px, 18);
  assert.deepEqual(book.reader_options, { wordSpace: 2 });
});

test("active format edits do not overwrite global layout or copy scoped gestures", () => {
  const patch = patchForFormat(globalStyle, "pdf", {
    font_size_px: 21,
    reader_options: { swipe: false, wordSpace: 5 },
  });
  const next = { ...globalStyle, ...patch };
  assert.equal(next.font_size_px, 18);
  assert.equal(next.reader_options.swipe, false);
  assert.equal(next.reader_options.wordSpace, 1);
  assert.deepEqual(next.reader_options.formats.pdf, {
    font_size_px: 21,
    reader_options: { measure: 760, wordSpace: 5 },
  });
  assert.equal(globalStyle.reader_options.formats.pdf.font_size_px, 20);
});

test("capturing a preset never recurses, captures PDF state or copies gesture settings", () => {
  const snapshot = captureProfile({
    ...globalStyle,
    pdf_adaptive: true,
    custom_css: "body{}",
  });
  assert.deepEqual(snapshot, {
    font_size_px: 18,
    reader_options: { measure: 880, wordSpace: 1 },
  });
  assert.deepEqual(captureProfile(snapshot), snapshot);
});

test("night schedule supports midnight, exact boundaries and equal hours", () => {
  assert.deepEqual(
    [19, 20, 23, 0, 5, 6].map((hour) => isNight(hour)),
    [false, true, true, true, true, false],
  );
  assert.equal(isNight(11, 8, 13), true);
  assert.equal(isNight(12, 12, 12), false);
});

test("mirrored turns, one-handed taps, desktop and reduced motion", () => {
  assert.equal(tapAction(0.2, {}, false, false), "off");
  assert.equal(tapAction(0.2, {}, true, false), "previous");
  assert.equal(tapAction(0.2, {}, true, true), "next");
  assert.equal(
    tapAction(0.35, { left: "next", edge: 40 }, true, false),
    "next",
  );
  assert.equal(
    tapAction(0.5, { center: "bookmark", edge: 99 }, true, false),
    "bookmark",
  );
  for (const mode of ["curl", "slide", "none", "fade", "push"]) {
    assert.equal(pageMotion(mode, false, {}), mode);
    assert.equal(pageMotion(mode, true, {}), "none");
    assert.equal(pageMotion(mode, false, { reduced: true }), "none");
  }
});

test("a restored profile rejects invalid values and limits extreme layout numbers", () => {
  const style = captureProfile({
    font_size_px: 400,
    line_height: NaN,
    page_turn_mode: "unstable",
    brightness: -1,
    bold_text: "yes",
    direction: "invalid",
    custom_fg_hex: "red;} body {display:none",
    reader_options: { measure: Infinity, wordSpace: -2 },
  });
  assert.deepEqual(style, {
    font_size_px: 36,
    brightness: 0.35,
    reader_options: { wordSpace: 0 },
  });
});
test("profiles keep reading aids, paper and sound settings without copying audio preferences", () => {
  const style = {
    reading_ruler_mode: "pointer",
    reading_ruler_opacity: 0.6,
    paragraph_focus_zen_card: true,
    page_turn_sound_volume: 0.25,
    paper_texture: true,
  };
  assert.deepEqual(
    captureProfile({ ...style, reader_options: { audio: { voice: "test" } } }),
    style,
  );
});
test("book styles cannot hide global profile lists or replace audio settings", () => {
  const book = {
    font_size_px: 400,
    reader_options: {
      profiles: { lost: {} },
      audio: { voice: "bad" },
      wordSpace: 15,
    },
  };
  const active = effectiveTypography(globalStyle, "pdf", book);
  assert.deepEqual(
    active.reader_options.profiles,
    globalStyle.reader_options.profiles,
  );
  assert.equal(active.reader_options.audio, undefined);
  assert.equal(active.font_size_px, 36);
  assert.equal(active.reader_options.wordSpace, 12);
});
test("invalid saved gestures and motion use the platform defaults", () => {
  assert.equal(
    tapAction(0.04, { left: "broken", edge: NaN }, true, false),
    "previous",
  );
  assert.equal(tapAction(0.97, { right: 1 }, true, true), "previous");
  assert.equal(pageMotion("broken", false, {}), "curl");
  assert.equal(isNight(1, -10, 30), false);
});
test("a manual layout disables an inherited automatic spread when applying a preset", () => {
  assert.equal(
    captureProfile({ view_mode: "single" }).reader_options?.autoSpread,
    false,
  );
  assert.equal(
    captureProfile({
      view_mode: "double",
      reader_options: { autoSpread: true },
    }).reader_options.autoSpread,
    true,
  );
});
test("the active format cannot swallow profile registry updates", () => {
  const patch = patchForFormat(globalStyle, "pdf", {
    reader_options: { formats: {} },
  });
  assert.deepEqual(patch.reader_options.formats, {});
});

import { createPreferenceWriter } from "../src/lib/readerPreferenceWriter.ts";

test("names are distinct, bounded and safe for object keys", () => {
  const profiles = { Novel: {} };
  for (const name of [
    "",
    "  ",
    " novel ",
    "Ｎｏｖｅｌ",
    "constructor",
    "__proto__",
    "\n\u202e",
    "a".repeat(37),
  ])
    assert.equal(validProfileName(name, profiles), false);
  assert.ok(validProfileName("Jurnal", profiles));
  assert.equal(validProfileName("Jurnal", Array(24).fill({})), false);
});
test("automatic spreads respond to the available stage, never a phone or scroll", () => {
  assert.equal(spreadEnabled("single", true, false, 700, 600), true);
  for (const a of [
    ["double", true, true, 932, 400],
    ["double", true, false, 699, 500],
    ["double", true, false, 800, 820],
    ["scroll", true, false, 1100, 500],
    ["single", false, false, 1100, 500],
  ])
    assert.equal(spreadEnabled(...a), false);
  assert.equal(spreadEnabled("double", false, false, 770, 910), true);
});
test("rapid style edits coalesce per book, reopens wait for saves and rollback uses the last confirmed snapshot", async () => {
  const pending = [],
    store = [],
    rollbacks = [];
  const writer = createPreferenceWriter(
    (key, value) =>
      new Promise((resolve, reject) => {
        store.push([key, value]);
        pending.push({ resolve, reject });
      }),
  );
  const write = (key, prev, value) =>
    writer.write(key, prev, value, (old) => rollbacks.push(old));
  const first = write("A", 10, 11),
    second = write("A", 11, 12),
    third = write("A", 12, 13),
    other = write("B", 1, 2);
  let reopened = false;
  const flush = writer.flush("A").then(() => {
    reopened = true;
  });
  assert.deepEqual(store, [
    ["A", 11],
    ["B", 2],
  ]);
  pending[0].resolve();
  pending[1].resolve();
  assert.equal(await first, true);
  await other;
  assert.equal(reopened, false);
  assert.deepEqual(store.at(-1), ["A", 13]);
  pending[2].reject(Error());
  assert.deepEqual(await Promise.all([second, third]), [false, false]);
  await flush;
  assert.deepEqual(rollbacks, [11]);
  assert.ok(reopened);
});
test("two failed writes never restore an unconfirmed style or strand a later reset", async () => {
  const failed = [];
  const writer = createPreferenceWriter(async (_, n) => {
    if (n) throw Error();
  });
  const a = writer.write("book", 10, 15, (x) => failed.push(x));
  const b = writer.write("book", 15, 22, (x) => failed.push(x));
  await Promise.all([a, b]);
  assert.deepEqual(failed, [10]);
  assert.equal(await writer.write("book", 10, null, () => assert.fail()), true);
});

import {
  twoFingerAction,
  wheelNavigation,
  brightnessFromDrag,
} from "../src/lib/readerProfiles.ts";
test("one horizontal gesture consumes momentum and mirrors only horizontal movement for RTL", () => {
  const move = wheelNavigation();
  assert.equal(move(100, 0, 0, 0, false, true, false), undefined);
  assert.equal(move(20, 0, 0, 10, true, true, false), "pending");
  assert.equal(move(50, 2, 0, 20, true, true, false), "next");
  for (let t = 40; t <= 900; t += 20)
    assert.equal(move(75, 0, 0, t, true, true, false), "pending");
  assert.equal(move(1, 0, 2, 1140, true, true, true), "previous");
  assert.equal(move(0, 3, 1, 1400, true, true, true), "next");
  assert.equal(move(0, 100, 0, 1700, true, false, true), undefined);
  assert.equal(move(80, 60, 0, 2000, true, true, true), undefined);
});
test("pinch, two-finger chapter and brightness gestures do not compete", () => {
  const start = { cx: 200, cy: 100, distance: 120 };
  const both = { pinch: true, chapters: true };
  assert.deepEqual(twoFingerAction(start, { ...start, cx: 80 }, 19, both), {
    chapter: 1,
  });
  assert.deepEqual(
    twoFingerAction(start, { ...start, distance: 390 }, 19, both),
    { font: 36 },
  );
  assert.equal(
    twoFingerAction(start, { ...start, distance: 180, cx: 50 }, 19, {
      chapters: true,
    }),
    undefined,
  );
  assert.equal(
    twoFingerAction(start, { ...start, distance: 180, cx: 50 }, 19, both),
    undefined,
  );
  assert.equal(brightnessFromDrag(150, -50, 500, 0.7), undefined);
  assert.equal(brightnessFromDrag(5, -400, 500, 0.7), 1.1);
  assert.equal(brightnessFromDrag(5, 400, 500, 0.7), 0.35);
});

test("named profiles restore implicit layout defaults after a different preset", () => {
  const style = snapshotProfile({
    view_mode: "single",
    reader_options: { audio: { voice: "test" } },
  });
  const changed = {
    ...globalStyle,
    reader_options: {
      ...globalStyle.reader_options,
      autoSpread: true,
      hyphens: false,
    },
  };
  assert.deepEqual(mergeStyle(changed, style).reader_options, {
    ...globalStyle.reader_options,
    measure: 860,
    wordSpace: 0,
    autoSpread: false,
    hyphens: true,
  });
});
test("invalid global paper and font values cannot leak into the reader", () => {
  const active = effectiveTypography(
    {
      ...globalStyle,
      font_family: "aaa; display:none",
      custom_bg_hex: "red;}",
      custom_fg_hex: "url(#x)",
    },
    "epub",
  );
  assert.equal(active.font_family, "serif");
  assert.equal(active.custom_bg_hex, "");
  assert.equal(active.custom_fg_hex, "");
});
