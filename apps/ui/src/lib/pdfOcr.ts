import { createWorker, OEM, PSM, type Worker } from "tesseract.js";

// Serialize scans and reuse the model during batches. Release WASM memory on idle.
let active: Worker | undefined;
let language = "";
let idle: ReturnType<typeof setTimeout> | undefined;
let queue = Promise.resolve();

function dispose() {
  void active?.terminate();
  active = undefined;
}

async function recognize(bytes: Uint8Array, lang: string) {
  clearTimeout(idle);
  if (language !== lang) dispose();
  language = lang;
  const root = new URL("/ocr/", window.location.href).href;
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    const failure = new Promise<never>((_, reject) => {
      timer = setTimeout(
        () => reject(new Error("Page recognition timed out")),
        90000,
      );
    });
    if (!active) {
      const init = new Promise<Worker>((resolve, reject) => {
        createWorker(lang, OEM.LSTM_ONLY, {
          workerPath: root + "worker.min.js",
          workerBlobURL: false,
          corePath: root + "core.js",
          langPath: root,
          cacheMethod: "none",
          errorHandler: reject,
        }).then(resolve, reject);
      });
      active = await Promise.race([init, failure]);
      await Promise.race([
        active.setParameters({ tessedit_pageseg_mode: PSM.AUTO }),
        failure,
      ]);
    }
    const png = new Blob([new Uint8Array(bytes)], { type: "image/png" });
    const result = await Promise.race([
      active.recognize(png, {}, { text: false, tsv: true }),
      failure,
    ]);
    if (!result.data.tsv) throw new Error("Empty recognition result");
    idle = setTimeout(dispose, 15000);
    return result.data.tsv;
  } catch (error) {
    dispose();
    throw error;
  } finally {
    clearTimeout(timer);
  }
}

export function recognizePdfImage(
  bytes: Uint8Array,
  lang: "ind" | "eng" | "ind+eng",
) {
  if (
    bytes.length > 20 * 1024 * 1024 ||
    ![137, 80, 78, 71, 13, 10, 26, 10].every((v, i) => bytes[i] === v)
  )
    throw new Error("Invalid page image");
  const job = queue.then(() => recognize(bytes, lang));
  queue = job.then(
    () => undefined,
    () => undefined,
  );
  return job;
}
