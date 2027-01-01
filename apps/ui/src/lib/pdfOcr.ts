import { onReaderIdle } from "./pdfRetention";
import { validateScanImage } from "./ocrPreparation";
import { createWorker, OEM, PSM, type Worker } from "tesseract.js";

// Serialize scans and reuse the model during batches. Release WASM memory on idle.
let active: Worker | undefined;
let language = "";
let idle: ReturnType<typeof setTimeout> | undefined;
let queue = Promise.resolve();
let pendingBytes = 0;
let pendingJobs = 0;

function dispose() {
  clearTimeout(idle);
  idle = undefined;
  const worker = active;
  active = undefined;
  return worker?.terminate().catch(() => undefined);
}

async function recognize(
  bytes: Uint8Array,
  lang: string,
  blocks: boolean,
  signal?: AbortSignal,
) {
  signal?.throwIfAborted();
  clearTimeout(idle);
  if (language !== lang) await dispose();
  signal?.throwIfAborted();
  language = lang;
  const root = new URL("/ocr/", window.location.href).href;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let onAbort: (() => void) | undefined;
  try {
    const failure = new Promise<never>((_, reject) => {
      onAbort = () => reject(signal?.reason);
      signal?.addEventListener("abort", onAbort, { once: true });
      timer = setTimeout(
        () => reject(new Error("Page recognition timed out")),
        90000,
      );
    });
    if (!active) {
      const languages = ["ind", "eng", "ind+eng"].includes(lang)
        ? lang
        : [
            {
              code: lang,
              data: await Promise.race([
                import("./tauri").then((api) => api.readOcrLanguage(lang)),
                failure,
              ]),
            },
          ];
      signal?.throwIfAborted();
      const init = new Promise<Worker>((resolve, reject) => {
        createWorker(languages, OEM.LSTM_ONLY, {
          workerPath: root + "worker.min.js",
          workerBlobURL: false,
          corePath: root + "core.js",
          langPath: root,
          cacheMethod: "none",
          errorHandler: reject,
        }).then(resolve, reject);
      });
      try {
        active = await Promise.race([init, failure]);
      } catch (error) {
        void init.then((worker) => worker.terminate()).catch(() => undefined);
        throw error;
      }
      await Promise.race([
        active.setParameters({ tessedit_pageseg_mode: PSM.AUTO }),
        failure,
      ]);
    }
    signal?.throwIfAborted();
    // The pinned browser adapter accepts a byte array through its Buffer
    // input path. Blob conversion leaves an asynchronous FileReader that
    // may try posting to a terminated worker after cancellation.
    const png = bytes as Parameters<Worker["recognize"]>[0];
    const result = await Promise.race([
      active.recognize(png, {}, { text: false, tsv: !blocks, blocks }),
      failure,
    ]);
    if (!blocks && !result.data.tsv)
      throw new Error("Empty recognition result");
    idle = setTimeout(() => void dispose(), 15000);
    return result.data;
  } catch (error) {
    dispose();
    throw error;
  } finally {
    clearTimeout(timer);
    if (onAbort) signal?.removeEventListener("abort", onAbort);
  }
}

function enqueue(
  bytes: Uint8Array,
  lang: string,
  blocks: boolean,
  signal?: AbortSignal,
) {
  signal?.throwIfAborted();
  validateScanImage(bytes);
  if (lang !== "ind+eng" && !/^[a-z]{3}$/.test(lang))
    throw new RangeError("Invalid language");
  if (pendingJobs >= 8 || pendingBytes + bytes.byteLength > 40 * 1024 * 1024)
    throw new RangeError("Scan queue full");
  pendingJobs++;
  pendingBytes += bytes.byteLength;
  const job = queue
    .then(() => recognize(bytes, lang, blocks, signal))
    .finally(() => {
      pendingJobs--;
      pendingBytes -= bytes.byteLength;
    });
  queue = job.then(
    () => undefined,
    () => undefined,
  );
  if (!signal) return job;
  // Release the caller immediately even when another scan owns the worker.
  return new Promise<Awaited<typeof job>>((resolve, reject) => {
    const abort = () => reject(signal.reason);
    signal.addEventListener("abort", abort, { once: true });
    job
      .then(resolve, reject)
      .finally(() => signal.removeEventListener("abort", abort));
  });
}

export async function recognizePdfImage(
  bytes: Uint8Array,
  lang: string,
  signal?: AbortSignal,
) {
  return (await enqueue(bytes, lang, false, signal)).tsv!;
}

// Crops have their own coordinate frame. Never save them as a full OCR page.
export async function recognizePdfRegion(
  bytes: Uint8Array,
  signal: AbortSignal,
) {
  const data = await enqueue(bytes, "ind+eng", true, signal);
  return (data.blocks ?? []).flatMap((block) =>
    block.paragraphs.flatMap((p) => p.lines),
  );
}

export function forgetLanguage(code: string) {
  void queue.then(() => {
    if (language === code) dispose();
  });
}

// Queue disposal behind pending requests without interrupting an active scan.
export async function releaseOcrWorker() {
  queue = queue.then(async () => {
    await dispose();
  });
  await queue;
}

const unsubscribeIdle = onReaderIdle(() => void releaseOcrWorker());
if (import.meta.hot)
  import.meta.hot.dispose(() => {
    unsubscribeIdle();
    void releaseOcrWorker();
  });
