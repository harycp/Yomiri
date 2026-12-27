import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { english } from "../src/lib/en.ts";
import {
  APP_LANGUAGES,
  builtinLabel,
  countLabel,
  displayAuthor,
  normalizeLocale,
  setAppLocale,
  tr,
} from "../src/lib/i18n.ts";

test("Indonesian remains the default, including for unsupported preferences", () => {
  for (const locale of [null, undefined, "", "id-ID", "unknown", "enough"]) {
    assert.equal(normalizeLocale(locale), "id");
  }
  for (const locale of ["en", "en-US", "EN_gb"]) {
    assert.equal(normalizeLocale(locale), "en");
  }
  for (const { id } of APP_LANGUAGES) assert.equal(normalizeLocale(id), id);
});

test("every message keeps its placeholders and every catalog has English labels", () => {
  const slots = (text) => (text.match(/\{\d+\}/g) ?? []).sort();
  for (const [key, value] of Object.entries(english)) {
    assert.ok(value.trim(), key);
    assert.deepEqual(slots(value), slots(key), key);
  }
  const presets = JSON.parse(
    readFileSync(new URL("../src/lib/catalogs.json", import.meta.url), "utf8"),
  );
  for (const { category, desc } of presets) {
    assert.ok(english[category], category);
    assert.ok(english[desc], desc);
  }
});

test("switching languages preserves user text and respects singular counts", () => {
  setAppLocale("en");
  assert.equal(tr("Pengaturan"), "Settings");
  assert.equal(
    tr("Tidak ada hasil untuk “{0}”", "Buku {1} $&"),
    "No results for “Buku {1} $&”",
  );
  assert.equal(builtinLabel("Klasik dunia"), "World classics");
  assert.equal(builtinLabel("untitled"), "untitled");
  assert.equal(builtinLabel("__proto__"), "__proto__");
  assert.equal(displayAuthor("Penulis Tidak Diketahui"), "Author unavailable");
  assert.equal(displayAuthor("Buku"), "Buku");
  assert.equal(countLabel("buku", 0), "0 books");
  assert.equal(countLabel("buku", 1), "1 book");
  assert.equal(countLabel("hari", 2), "2 days");
  setAppLocale("id");
  assert.equal(tr("Pengaturan"), "Pengaturan");
  assert.equal(countLabel("buku", 1), "1 buku");
  assert.equal(tr("Halaman {0}", 5), "Halaman 5");
  assert.equal(builtinLabel("Klasik dunia"), "Klasik dunia");
  assert.equal(displayAuthor(null), "Penulis tidak diketahui");
});
