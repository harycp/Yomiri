// Run from the local Vite server. Synthetic data only, no native bridge.
import {
  prepareScan,
  regionText,
  recognitionScore,
} from "../src/lib/ocrPreparation.ts";
import {
  recognizePdfImage,
  recognizePdfRegion,
  releaseOcrWorker,
} from "../src/lib/pdfOcr.ts";

const lines = [
  "Perpustakaan untuk semua",
  "Buku dan ilmu pengetahuan",
  "Books from the local library",
  "Reading every day",
];
async function image(degrees) {
  const canvas = document.createElement("canvas");
  canvas.width = 1100;
  canvas.height = 1100;
  const ctx = canvas.getContext("2d");
  ctx.fillStyle = "white";
  ctx.fillRect(0, 0, 1100, 1100);
  ctx.translate(550, 550);
  ctx.rotate((degrees * Math.PI) / 180);
  ctx.fillStyle = "black";
  ctx.font = "40px Arial";
  lines.forEach((line, i) => ctx.fillText(line, -380, -220 + 75 * i));
  const blob = await new Promise((resolve) => canvas.toBlob(resolve));
  canvas.width = canvas.height = 0;
  return new Uint8Array(await blob.arrayBuffer());
}

const log = document.querySelector("pre");
function verify(ok, label) {
  if (!ok) throw Error(label);
  log.textContent += label + " ✓\n";
}
async function check() {
  const bytes = await image(0);
  const controller = new AbortController();
  const first = recognizePdfImage(bytes, "ind+eng");
  const pending = recognizePdfImage(bytes, "ind+eng", controller.signal);
  controller.abort();
  verify(
    await pending.then(
      () => false,
      (error) => error.name === "AbortError",
    ),
    "Batal saat mengantre",
  );
  verify(regionText(await first) === lines.join("\n"), "Teks dua bahasa");
  for (const angle of [0, 3, 90, 180, 270]) {
    const signal = new AbortController().signal;
    const result = await prepareScan(
      await image(angle),
      { clean: true, rotation: "auto", signal },
      (data) => recognizePdfImage(data, "ind+eng", signal),
    );
    verify(
      regionText(result) === lines.join("\n"),
      angle + "° · skor " + Math.round(recognitionScore(result)),
    );
    const words = result
      .split("\n")
      .filter((s) => s.startsWith("5\t"))
      .map((s) => s.split("\t").slice(6, 10).map(Number));
    verify(
      words.length >= 12 &&
        words.every(
          ([x, y, w, h]) =>
            x >= 0 &&
            y >= 0 &&
            w > 0 &&
            h > 0 &&
            x + w <= 1100 &&
            y + h <= 1100,
        ),
      angle + "° · posisi kata",
    );
  }
  const blocks = await recognizePdfRegion(bytes, new AbortController().signal);
  verify(blocks.length === 4, "Pembacaan area");
  const abort = new AbortController();
  const running = recognizePdfImage(bytes, "ind+eng", abort.signal);
  setTimeout(() => abort.abort(), 1);
  verify(
    await running.then(
      () => false,
      (error) => error.name === "AbortError",
    ),
    "Batal saat membaca",
  );
  const next = await recognizePdfImage(bytes, "eng");
  verify(
    regionText(next).includes("local library"),
    "Mesin dapat dipakai kembali",
  );
}
check()
  .then(
    () => {
      log.dataset.status = "passed";
    },
    (error) => {
      log.dataset.status = "failed";
      log.textContent += String(error);
    },
  )
  .finally(releaseOcrWorker);
