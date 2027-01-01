import { resolveInternalLink } from "../src/lib/readerEngine.ts";
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  capturePoint,
  sameReference,
  emptyTrail,
  visit,
  travel,
  sectionNumber,
  bibliography,
  previewScale,
  localIllustration,
} from "../src/lib/readerReferences.ts";
import {
  pdfLimit,
  trimIdle,
  configurePdfRetention,
  idleLimit,
  onLimitChange,
} from "../src/lib/pdfRetention.ts";

test("reference navigation retains exact offsets and branches when the user chooses another source", () => {
  const a = { book: "a", index: 48, offset: 77 },
    b = { book: "b", index: 2, anchor: "sources" },
    c = { book: "b", index: 3 };
  const trail = visit(visit(emptyTrail(), a), b);
  const back = travel(trail, c, "past");
  assert.deepEqual(back.target, b);
  const origin = travel(back.trail, b, "past");
  assert.deepEqual(origin.target, a);
  assert.equal(travel(origin.trail, a, "past"), null);
  const next = travel(origin.trail, a, "future");
  assert.deepEqual(next.target, b);
  assert.deepEqual(travel(next.trail, b, "future").target, c);
  assert.equal(travel(visit(next.trail, b), c, "future"), null);
  assert.deepEqual(trail.past, [a, b]);
});
test("history is bounded, including when the reader reverses direction", () => {
  let trail = emptyTrail();
  for (let i = 0; i < 500; i++) trail = visit(trail, i);
  assert.equal(trail.past.length, 40);
  assert.equal(trail.past[0], 0);
  for (let i = 0; i < 40; i++) trail = travel(trail, 500 - i, "past").trail;
  assert.equal(trail.future.length, 40);
  assert.equal(trail.past.length, 0);
});
test("user page numbers map to valid physical pages only", () => {
  assert.equal(sectionNumber("49", 50), 48);
  for (const n of ["0", "1.5", "-1", "51", "1e1", " ", "", "99999999999999999"])
    assert.equal(sectionNumber(n, 50), null);
});
test("bibliography follows nested toc and shared sections, rejects future invalid targets", () => {
  const child = {
    label: "Bab IV. Daftar Pustaka",
    section_index: 0,
    href: "text#sources",
    children: [],
  };
  const root = { label: "Works Cited", section_index: 40, children: [child] };
  assert.deepEqual(bibliography([root], [{}]), { index: 0, anchor: "sources" });
  assert.deepEqual(
    bibliography([], [{ title: "Introduction" }, { title: "References" }]),
    { index: 1, anchor: null },
  );
  assert.equal(bibliography([root], []), null);
  assert.equal(
    bibliography([], [{ title: "My references to the ocean" }]),
    null,
  );
});
test("expanded images stay inside the book and never use an external origin", () => {
  const origin = "http://yomiri.localhost";
  const valid = (s) => localIllustration(s, origin, "id");
  assert.ok(valid(origin + "/book/id/asset/path/page.jpg"));
  assert.ok(valid("data:image/jpeg;base64,YQ=="));
  assert.ok(
    localIllustration(
      "yomiri://localhost/book/id/asset/a.png",
      "yomiri://localhost",
      "id",
    ),
  );
  for (const bad of [
    "file:///book/id/asset/x",
    origin + ".example/book/id/asset/x",
    origin + "/book/id/asset/../raw",
    origin + "/book/id/asset/%2e%2e/raw",
    origin + "/book/other/asset/a",
    origin + "/book/id/asset/a%5cb",
    "data:image/svg+xml;base64,AA==",
  ])
    assert.equal(valid(bad), false);
});
test("PDF preview respects surface and pixel limits on high DPI displays", () => {
  for (const [w, h] of [
    [3000, 3000],
    [600, 800],
    [100, 10000],
  ]) {
    const k = previewScale(w, h, 2000, 4);
    assert.ok(w * h * k * k <= 3000001);
    assert.ok(Math.max(w, h) * k <= 4096);
  }
  for (const value of [0, -1, Infinity, NaN])
    assert.equal(previewScale(value, 2, 30, 1), null);
});
test("cache limits apply only to unreferenced documents and invalid settings use safe defaults", () => {
  const entries = new Map([
    ["active", { refCount: 2 }],
    ["old", { refCount: 0 }],
    ["new", { refCount: 0 }],
  ]);
  const off = onLimitChange(() =>
    trimIdle(entries, idleLimit(), (id) => entries.delete(id)),
  );
  configurePdfRetention(1);
  assert.deepEqual([...entries.keys()], ["active", "new"]);
  configurePdfRetention(0);
  assert.deepEqual([...entries.keys()], ["active"]);
  for (const n of [100, -1, "4", NaN, undefined]) assert.equal(pdfLimit(n), 1);
  off();
  configurePdfRetention(1);
});

test("link resolution handles unicode, queries, case and ambiguous filenames", () => {
  const sections = [
    "a/start.xhtml",
    "b/latihan 1.xhtml",
    "c/latihan 1.xhtml",
    "b/End.xhtml",
    "b/end.xhtml",
  ].map((href) => ({ href }));
  const resolve = (url) =>
    resolveInternalLink(0, "a/start.xhtml", url, sections);
  assert.deepEqual(resolve("../b/latihan%201.xhtml?x#cat%20%C3%A9"), {
    sectionIndex: 1,
    fragment: "cat é",
  });
  assert.deepEqual(resolve("?x#same"), { sectionIndex: 0, fragment: "same" });
  assert.deepEqual(resolve("../b/End.xhtml"), {
    sectionIndex: 3,
    fragment: null,
  });
  for (const bad of [
    "//other/start.xhtml",
    "data:text/html,start.xhtml",
    "file:///a/start.xhtml",
    "%2F%2Fhost/start.xhtml",
    "../../start.xhtml",
    "latihan%201.xhtml",
    "../b/END.xhtml",
    "../missing/end.xhtml",
    "foo:#id",
  ])
    assert.equal(resolve(bad), null, bad);
});
test("return during pending render retains offsets, note targets and mode", () => {
  const point = { book: "a", index: 0, offset: 110, reflow: true, anchor: "x" };
  assert.deepEqual(capturePoint(point, true), point);
  assert.equal(capturePoint(point, false, -2).offset, 0);
  assert.ok(sameReference(point, { ...point }));
  for (const changed of [
    { noteId: "id" },
    { offset: 107 },
    { book: "b" },
    { reflow: false },
    { xpath: "/root/p[1]" },
  ])
    assert.ok(!sameReference(point, { ...point, ...changed }));
});
test("bibliography keeps encoded and multi-part anchors without following cycles", () => {
  const node = {
    label: "References",
    href: "source#notes%20final#1",
    section_index: 0,
    children: [],
  };
  const root = { label: "Root", children: [] };
  root.children = [root, node];
  assert.deepEqual(bibliography([root], [{}]), {
    index: 0,
    anchor: "notes final#1",
  });
});
