// Drive the mounted reader through the same tab action in both versions.
import { createRoot } from "react-dom/client";
import { ReaderWorkspace } from "../src/components/reader/ReaderWorkspace";
import { useYomiriStore as store } from "../src/store/useYomiriStore";
import "../src/styles/yomiri-theme.css";
import { setupPdf } from "./syntheticPdf.mjs";

const { book, bytes } = setupPdf(store, 240);
book.cover_hash = "fixture";
// Count backing store allocations for the visible page, excluding ink and thumbnails.
let allocations = 0;

const widthDescriptor = Object.getOwnPropertyDescriptor(
  HTMLCanvasElement.prototype,
  "width",
);
Object.defineProperty(HTMLCanvasElement.prototype, "width", {
  ...widthDescriptor,
  set(value) {
    if (value > 0 && this.matches("[data-pdf-page] > canvas.block"))
      allocations++;
    widthDescriptor.set.call(this, value);
  },
});
function Reader() {
  const tab = store((s) => s.openTabs[0]);
  return <ReaderWorkspace tab={tab} suspended={false} />;
}
createRoot(document.querySelector("#root")).render(<Reader />);

const numbered = new URLSearchParams(location.search).has("numbered");
const frame = () => new Promise((resolve) => requestAnimationFrame(resolve));
const active = () => store.getState().openTabs[0].currentSection;
const position = () => store.getState().progressByBookId[book.id];
const textSelector = ".hr-pdf-text-layer span, span[role=presentation]";
async function ready(index, previous) {
  const start = performance.now();
  while (performance.now() - start < 15000) {
    await frame();
    const page = document.querySelector('[data-pdf-page="' + index + '"]');
    const text = page?.querySelector(textSelector);
    const canvas = page?.querySelector("canvas");
    const rect = page?.getBoundingClientRect();
    if (
      active() === index &&
      text &&
      text !== previous &&
      canvas?.width &&
      canvas.height &&
      rect.top < innerHeight &&
      rect.bottom > 0
    ) {
      if (numbered && index > 0) {
        if (!page.textContent.includes("Page-" + index + "-end")) continue;
        const scale = canvas.width / (index % 5 === 2 ? 800 : 600);
        const pixel = canvas
          .getContext("2d")
          .getImageData(20 * scale, canvas.height - 20 * scale, 1, 1).data;
        if (pixel[3] !== 255 || Math.abs(pixel[0] - index) > 1) continue;
      }
      return;
    }
  }
  throw Error("Page " + index + " not visible, active " + active());
}
window.firstPage = ready(0).then(async () => {
  const elapsed = performance.now();
  const hash = await crypto.subtle.digest("SHA-256", bytes);
  return {
    elapsed,
    sha256: Array.from(new Uint8Array(hash), (b) =>
      b.toString(16).padStart(2, "0"),
    ).join(""),
  };
});
window.turnPage = async (index) => {
  const start = performance.now();
  // A reused page container can still hold the previous page's text.
  const previous = document
    .querySelector("[data-pdf-page]")
    ?.querySelector(textSelector);
  store.getState().setTabSection(book.id, index);
  await ready(index, previous);
  return performance.now() - start;
};
window.scrubPages = async () => {
  for (const index of [2, 17, 119, 61, 0, 203, 47, 49, 48]) {
    store.getState().setTabSection(book.id, index);
    await frame();
  }
  await ready(48);
};
window.checkPage = async (index) => {
  await ready(index);
  const start = performance.now();
  while (
    position()?.chapter_index !== index &&
    performance.now() - start < 2500
  )
    await frame();
  if (position()?.chapter_index !== index || position()?.page !== index + 1)
    throw Error(
      "Saved page differs from " + (index + 1) + ": " + position()?.page,
    );
  const pages = [...document.querySelectorAll("[data-pdf-page]")];
  const pixels = pages.reduce((total, page) => {
    const canvas = page.querySelector("canvas");
    return total + (canvas ? canvas.width * canvas.height : 0);
  }, 0);
  if (!pixels || pages.length > 12 || pixels > 12000000)
    throw Error("Canvas retention " + pages.length + " " + pixels);
  return { page: index + 1, allocations, canvases: pages.length, pixels };
};
