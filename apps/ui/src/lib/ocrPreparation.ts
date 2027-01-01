/** Local scan preparation. All coordinates are mapped back to the source page before indexing. */
export type ScanOptions = {
  clean: boolean;
  signal?: AbortSignal;
  expected?: string;
  rotation: "auto" | "0" | "90" | "180" | "270";
};

export function pageRange(
  first: number,
  last: number,
  count: number,
  saved: number[],
) {
  if (
    ![first, last, count].every(Number.isSafeInteger) ||
    first < 1 ||
    last < first ||
    last > count ||
    last - first >= 100000
  )
    return null;
  const existing = new Set(saved);
  const pages: number[] = [];
  for (let page = first - 1; page < last; page++)
    if (!existing.has(page)) pages.push(page);
  return pages;
}

// Bound both compressed and decoded sizes before handing a page to a decoder.
export function validateScanImage(bytes: Uint8Array) {
  if (
    bytes.length < 33 ||
    bytes.length > 20 * 1024 * 1024 ||
    ![137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82].every(
      (v, i) => bytes[i] === v,
    )
  )
    throw new RangeError("Invalid PNG");
  const data = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const w = data.getUint32(16),
    h = data.getUint32(20);
  // The source is capped at 2400. Allow padding for the deskewed canvas.
  if (!w || !h || Math.max(w, h) > 2600 || w * h > 6600000)
    throw new RangeError("Page dimensions");
}

// A blank or illustrated page is a successful scan with no text. Only actual
// engine/storage failures count towards the consecutive failure stop.
export async function runScanBatch(
  pages: number[],
  signal: AbortSignal,
  wait: () => Promise<void> | undefined,
  scan: (index: number) => Promise<{ plainText: string }>,
  progress: (done: number) => void,
) {
  const completed: number[] = [],
    empty: number[] = [],
    failed: number[] = [];
  let errors = 0;
  for (const page of pages) {
    if (signal.aborted) break;
    await wait();
    if (signal.aborted) break;
    try {
      const result = await scan(page);
      if (result.plainText.trim()) completed.push(page);
      else empty.push(page + 1);
      errors = 0;
    } catch {
      if (signal.aborted) break;
      failed.push(page + 1);
      errors++;
    }
    if (signal.aborted) break;
    progress(completed.length + empty.length + failed.length);
    if (errors >= 3) break;
  }
  return { completed, empty, failed, stopped: errors >= 3 };
}

// Normalize uneven lighting against the lightest sample in adjacent tiles.
// Remove isolated dots only when the surrounding eight pixels are paper.
export function cleanScan(
  pixels: Uint8ClampedArray,
  width: number,
  height: number,
) {
  const side = 32;
  const cols = Math.ceil(width / side);
  const paper = new Uint8Array(cols * Math.ceil(height / side));
  const gray = new Uint8Array(width * height);
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const i = y * width + x;
      const level =
        (77 * pixels[4 * i] +
          150 * pixels[4 * i + 1] +
          29 * pixels[4 * i + 2]) >>
        8;
      gray[i] = level;
      const k = (y >> 5) * cols + (x >> 5);
      paper[k] = Math.max(paper[k], level);
    }
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const i = y * width + x;
      const white = Math.max(80, paper[(y >> 5) * cols + (x >> 5)]);
      const isolated =
        x > 0 &&
        x + 1 < width &&
        y > 0 &&
        y + 1 < height &&
        gray[i] < white * 0.45 &&
        Math.min(
          gray[i - 1],
          gray[i + 1],
          gray[i - width],
          gray[i + width],
          gray[i - width - 1],
          gray[i - width + 1],
          gray[i + width - 1],
          gray[i + width + 1],
        ) >
          white * 0.8;
      const level = isolated ? 255 : 255 * ((1.35 * gray[i]) / white - 0.3);
      pixels[4 * i] = pixels[4 * i + 1] = pixels[4 * i + 2] = level;
    }
}

// Estimate baseline tilt by horizontal projection on a small thumbnail.
// Use a minimum improvement to avoid rotating illustrations and sparse pages.
export function estimateRotation(
  rgba: Uint8ClampedArray,
  width: number,
  height: number,
  auto: boolean,
) {
  const points: number[] = [];
  for (let i = 0; i < width * height; i++)
    if (rgba[i * 4] + rgba[i * 4 + 1] + rgba[i * 4 + 2] < 480)
      points.push(i % width, Math.floor(i / width));
  if (points.length < 120 || points.length > width * height * 0.65) return 0;
  const radius = width + height;
  const bins = new Uint32Array(2 * radius + 1);
  function score(degrees: number) {
    bins.fill(0);
    const sin = Math.sin((degrees * Math.PI) / 180),
      cos = Math.cos((degrees * Math.PI) / 180);
    let value = 0;
    for (let i = 0; i < points.length; i += 2) {
      const k = radius + Math.round(points[i] * sin + points[i + 1] * cos);
      value += 2 * bins[k] + 1;
      bins[k]++;
    }
    return value;
  }
  const original = score(0);
  let best = original,
    angle = 0;
  for (const base of auto ? [0, 90] : [0]) {
    for (let step = -8; step <= 8; step++) {
      const candidate = base + step * 0.5;
      const v = score(candidate);
      if (v > best) {
        best = v;
        angle = candidate;
      }
    }
  }
  return best > original * 1.09 ? angle : 0;
}

export function rotationGeometry(
  width: number,
  height: number,
  degrees: number,
) {
  const angle = (degrees * Math.PI) / 180;
  const c = Math.cos(angle),
    s = Math.sin(angle);
  const w = Math.ceil(Math.abs(width * c) + Math.abs(height * s) - 1e-7);
  const h = Math.ceil(Math.abs(width * s) + Math.abs(height * c) - 1e-7);
  return { width, height, w, h, c, s };
}

export function restoreBoxes(
  tsv: string,
  g: ReturnType<typeof rotationGeometry>,
) {
  const { width, height, w, h, c, s } = g;
  return tsv
    .split("\n")
    .map((row) => {
      const fields = row.split("\t");
      if (fields[0] === "1")
        fields.splice(6, 4, "0", "0", String(width), String(height));
      if (fields[0] === "5") {
        const [x, y, bw, bh] = fields.slice(6, 10).map(Number);
        if (
          fields.length < 12 ||
          fields[1] !== "1" ||
          !fields.slice(6, 10).every((v) => /^\d+$/.test(v)) ||
          x < 0 ||
          y < 0 ||
          bw <= 0 ||
          bh <= 0 ||
          x + bw > w ||
          y + bh > h
        )
          return "";
        const cx = x + bw / 2 - w / 2,
          cy = y + bh / 2 - h / 2;
        const mx = c * cx + s * cy + width / 2,
          my = -s * cx + c * cy + height / 2;
        const rx = (Math.abs(c * bw) + Math.abs(s * bh)) / 2;
        const ry = (Math.abs(s * bw) + Math.abs(c * bh)) / 2;
        const left = Math.max(0, Math.floor(mx - rx + 1e-6)),
          top = Math.max(0, Math.floor(my - ry + 1e-6));
        const right = Math.min(width, Math.ceil(mx + rx - 1e-6)),
          bottom = Math.min(height, Math.ceil(my + ry - 1e-6));
        if (!(right > left && bottom > top)) return "";
        fields.splice(
          6,
          4,
          ...[left, top, right - left, bottom - top].map(String),
        );
      }
      return fields.join("\t");
    })
    .join("\n");
}

function evidence(tsv: string) {
  let sum = 0,
    letters = 0;
  for (const row of tsv.split("\n")) {
    const f = row.split("\t");
    const conf = Number(f[10]),
      value = f[11]?.trim();
    if (
      f[0] !== "5" ||
      !value ||
      !f[10]?.trim() ||
      !Number.isFinite(conf) ||
      conf < 0 ||
      conf > 100 ||
      /[\uFFFD\p{Co}]|(.)\1{9,}/u.test(value)
    )
      continue;
    const weight = Math.min(16, value.match(/[\p{L}\p{N}]/gu)?.length ?? 0);
    sum += conf * weight;
    letters += weight;
  }
  return { score: sum / Math.max(1, letters), letters };
}

export function recognitionScore(tsv: string) {
  return evidence(tsv).score;
}

// Do not let a single confident word displace a whole paragraph, or prefer
// long strings of low-confidence noise over a correctly oriented short title.
export function betterScan(current: string, candidate: string) {
  const a = evidence(current),
    b = evidence(candidate);
  if (!b.letters || b.score < 20) return false;
  if (!a.letters) return true;
  if (b.letters < a.letters * 0.45 && a.score >= 30) return false;
  return (
    b.score > a.score + 5 ||
    (b.letters >= a.letters * 1.75 && b.score >= Math.max(45, a.score - 5))
  );
}

export function regionText(tsv: string) {
  const lines = new Map<string, string[]>();
  for (const row of tsv.split("\n")) {
    const fields = row.split("\t");
    if (fields[0] !== "5" || !fields[11]?.trim()) continue;
    const key = fields.slice(1, 5).join(":");
    if (!lines.has(key)) lines.set(key, []);
    lines.get(key)!.push(fields[11].trim());
  }
  return Array.from(lines.values(), (words) =>
    words
      .join(" ")
      .replace(
        /([\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]) (?=[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}])/gu,
        "$1",
      ),
  ).join("\n");
}

export async function prepareScan(
  bytes: Uint8Array,
  options: ScanOptions,
  recognize: (data: Uint8Array) => Promise<string>,
) {
  options.signal?.throwIfAborted();
  validateScanImage(bytes);
  const image = await createImageBitmap(
    new Blob([new Uint8Array(bytes)], { type: "image/png" }),
  );
  const { width, height } = image;
  const source = document.createElement("canvas"),
    output = document.createElement("canvas");
  try {
    options.signal?.throwIfAborted();
    if (Math.max(width, height) > 2400) throw new RangeError("Page dimensions");
    source.width = width;
    source.height = height;
    const ctx = source.getContext("2d", { willReadFrequently: true })!;
    ctx.fillStyle = "white";
    ctx.fillRect(0, 0, width, height);
    ctx.drawImage(image, 0, 0);
    if (options.clean) {
      const data = ctx.getImageData(0, 0, width, height);
      cleanScan(data.data, width, height);
      ctx.putImageData(data, 0, 0);
    }
    const scale = Math.min(1, 420 / Math.max(width, height));
    output.width = Math.max(1, Math.round(width * scale));
    output.height = Math.max(1, Math.round(height * scale));
    const target = output.getContext("2d", { willReadFrequently: true })!;
    target.drawImage(source, 0, 0, output.width, output.height);
    const auto = options.rotation === "auto";
    const sample = target.getImageData(0, 0, output.width, output.height).data;
    const degrees = auto
      ? estimateRotation(sample, output.width, output.height, true)
      : Number(options.rotation);
    async function run(angle: number, raw = false) {
      options.signal?.throwIfAborted();
      const geometry = rotationGeometry(width, height, angle);
      const { w, h, c, s } = geometry;
      output.width = w;
      output.height = h;
      target.fillStyle = "white";
      target.fillRect(0, 0, w, h);
      target.translate(w / 2, h / 2);
      target.transform(c, s, -s, c, 0, 0);
      target.drawImage(raw ? image : source, -width / 2, -height / 2);
      const blob = await new Promise<Blob | null>((resolve) =>
        output.toBlob(resolve, "image/png"),
      );
      if (!blob) throw new Error("PNG");
      options.signal?.throwIfAborted();
      const tsv = await recognize(new Uint8Array(await blob.arrayBuffer()));
      options.signal?.throwIfAborted();
      if (tsv.length > 2 * 1024 * 1024) throw new RangeError("Oversized scan");
      return restoreBoxes(tsv, geometry);
    }
    let best = await run(degrees);
    let bestAngle = degrees;
    async function retry(angle: number, raw = false) {
      try {
        const candidate = await run(angle, raw);
        if (betterScan(best, candidate)) {
          best = candidate;
          bestAngle = angle;
        }
      } catch (error) {
        options.signal?.throwIfAborted();
        if (!evidence(best).letters) throw error;
      }
    }
    // Avoid three expensive orientation retries on an empty sheet.
    if (!evidence(best).letters && sample.every((value) => value >= 250)) {
      if (options.clean) await retry(degrees, true);
      return best;
    }
    if (auto && recognitionScore(best) < 60) await retry(degrees + 180);
    // Weak contrast or a missed baseline can leave the first two attempts
    // unreadable. Limit additional attempts and always respect a manual angle.
    if (auto && recognitionScore(best) < 35) {
      await retry(degrees + 90, options.clean);
      if (recognitionScore(best) < 35)
        await retry(degrees + 270, options.clean);
    } else if (options.clean && recognitionScore(best) < 55)
      await retry(bestAngle, true);
    return best;
  } finally {
    image.close();
    source.width = source.height = output.width = output.height = 0;
  }
}
