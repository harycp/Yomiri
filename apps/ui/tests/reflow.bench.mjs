// Measure layout separately from PDF decoding, rendering and recognition.
import { performance } from "node:perf_hooks";
import {
  analyzePdfDocumentProfile,
  readPdfLayout,
} from "../src/lib/pdfReflowEngine.ts";
import { composeAdaptive } from "../src/lib/pdfAdaptive.ts";
import { sampleDocument } from "./reflowFixtures.mjs";

const doc = sampleDocument(1000);
const start = performance.now();
const profile = await analyzePdfDocumentProfile(doc);
console.log("Profile (ms)", (performance.now() - start).toFixed(2));
const times = [];
const adaptive = [];
let chars = 0;
for (let i = 0; i < 320; i++) {
  const t = performance.now();
  const layout = await readPdfLayout(doc, i, profile);
  const base = performance.now() - t;
  const composed = composeAdaptive(layout, profile, [], []);
  if (!layout.digital.charCount || composed.plain !== layout.digital.plainText)
    throw new Error("Text drift");
  if (i >= 20) {
    times.push(base);
    adaptive.push(performance.now() - t);
    chars += layout.digital.charCount;
  }
}
times.sort((a, b) => a - b);
adaptive.sort((a, b) => a - b);
console.log({
  pages: times.length,
  chars,
  medianMs: times[150],
  p95Ms: times[284],
  adaptiveTextP95Ms: adaptive[284],
});
