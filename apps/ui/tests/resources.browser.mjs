import { setTimeout as sleep } from "node:timers/promises";
import { withReaderBrowser } from "./readerBrowser.mjs";

await withReaderBrowser(async ({ call, evaluate, errors, port }) => {
  for (const width of [1280, 390, 320, 820]) {
    await call("Emulation.setDeviceMetricsOverride", {
      width,
      height: width === 820 ? 390 : 820,
      deviceScaleFactor: 3,
      mobile: width < 500,
    });
    await call("Page.navigate", {
      url:
        "http://127.0.0.1:" +
        port +
        "/tests/reflow.browser.html?resources&width=" +
        width,
    });
    const ready =
      "location.search.endsWith('width=" +
      width +
      "') && typeof window.verifyResources==='function'";
    for (let i = 0; i < 150; i++) {
      await sleep(200);
      if (await evaluate(ready)) break;
      if (errors.length || i === 149)
        throw Error(errors.join("\n") || "Reader failed to mount");
    }
    if (
      (await evaluate("window.verifyResources()")) !== "PASS" ||
      errors.length
    )
      throw Error(errors.join("\n") || "Resource check failed");
    const slider =
      "document.querySelector('input[type=range][aria-label=\"Posisi membaca\"]')";
    await evaluate(slider + ".focus()");
    for (const [key, code, page] of [
      ["ArrowRight", 39, 2],
      ["ArrowLeft", 37, 1],
    ]) {
      for (const type of ["keyDown", "keyUp"]) {
        await call("Input.dispatchKeyEvent", {
          type,
          key,
          code: key,
          windowsVirtualKeyCode: code,
        });
      }
      await sleep(400);
      const expected = "Halaman " + page + " dari 240";
      const { nodes } = await call("Accessibility.getFullAXTree");
      if (
        !nodes.some(
          (n) =>
            n.role?.value === "slider" &&
            n.name?.value === "Posisi membaca" &&
            (n.description?.value === expected ||
              n.value?.value === expected ||
              n.properties?.some(
                (p) => p.name === "valuetext" && p.value.value === expected,
              )),
        ) ||
        !(await evaluate(
          "document.activeElement === " +
            slider +
            " && document.activeElement.value === '" +
            page +
            "'",
        ))
      )
        throw Error(
          "Slider focus or spoken position: " +
            expected +
            " actual " +
            (await evaluate(slider + ".getAttribute('aria-valuetext')")),
        );
    }
    console.log("PDF resources and slider passed at width", width);
    if (width === 390 && process.env.YOMIRI_PDF_STEPS) {
      const count = Number(process.env.YOMIRI_PDF_STEPS);
      if (!Number.isSafeInteger(count) || count < 1 || count > 100000)
        throw Error("Invalid YOMIRI_PDF_STEPS");
      const times = [];
      for (let i = 1; i <= count; i++) {
        times.push(
          await evaluate("window.measurePage(" + ((i * 59) % 240) + ")"),
        );
        if (errors.length) throw Error(errors.join("\n"));
        if (i % 50 === 0 || i === count) {
          const ordered = times.splice(0).sort((a, b) => a - b);
          const percentile = (p) => ordered[Math.ceil(ordered.length * p) - 1];
          const heap = await call("Runtime.getHeapUsage");
          console.log({
            step: i,
            medianMs: percentile(0.5),
            p95Ms: percentile(0.95),
            heapMiB: Math.round(heap.usedSize / 1048576),
          });
        }
        await sleep(120);
      }
    }
  }
  // Verify the reflowable writer against real layout changes, including
  // switching profiles before the previous page's debounce expires.
  await call("Emulation.setDeviceMetricsOverride", {
    width: 1280,
    height: 820,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await call("Page.navigate", {
    url: "http://127.0.0.1:" + port + "/tests/reflow.browser.html?profiles",
  });
  for (let i = 0; i < 150; i++) {
    await sleep(200);
    if (
      await evaluate(
        "!!window.demo?.verify && !!document.querySelector('#yomiri-prose-root p')",
      )
    )
      break;
    if (errors.length || i === 149)
      throw Error(errors.join("\n") || "Reflowable reader failed to mount");
  }
  if ((await evaluate("window.demo.verify()")) !== "PASS" || errors.length)
    throw Error(errors.join("\n") || "Reader position changed");
  console.log("Reading position and profile rollback passed");
  for (const page of ["restore", "lock"]) {
    await call("Page.navigate", {
      url: "http://127.0.0.1:" + port + "/tests/" + page + ".browser.html",
    });
    for (let i = 0; i < 150; i++) {
      await sleep(200);
      if (errors.length) throw Error(errors.join("\n"));
      const status = await evaluate(
        "location.pathname.endsWith('/" +
          page +
          ".browser.html') && document.querySelector('#result')?.dataset.status",
      );
      if (status === "passed") break;
      if (status === "failed" || i === 149)
        throw Error(
          (await evaluate("document.body?.innerText.slice(-500)")) ||
            page + " timeout",
        );
    }
    console.log("Library check passed", page);
  }
  if (process.argv.includes("--extended")) {
    await call("Page.navigate", {
      url: "http://127.0.0.1:" + port + "/tests/ocr.browser.html",
    });
    for (let i = 0; i < 600; i++) {
      await sleep(200);
      const status = await evaluate(
        "location.pathname.endsWith('/ocr.browser.html') && document.querySelector('[data-status]')?.dataset.status",
      );
      if (errors.length || status === "failed" || i === 599)
        throw Error(
          errors.join("\n") ||
            (await evaluate("document.body.innerText.slice(-500)")) ||
            "OCR timeout",
        );
      if (status === "passed") break;
    }
    console.log("OCR passed");
  }
  if (process.argv.includes("--extended") || process.argv.includes("--panels")) {
    for (const [method, query] of [
      ["verifySpeech", "profiles&speech"],
      ["verifyDictionary", "profiles"],
      ["verifyStudy", "profiles&study"],
      ["verifyReferences", "profiles&references"],
    ]) {
      await call("Page.navigate", {
        url: "http://127.0.0.1:" + port + "/tests/reflow.browser.html?" + query,
      });
      for (let i = 0; i < 150; i++) {
        await sleep(200);
        if (errors.length) throw Error(errors.join("\n"));
        if (
          await evaluate(
            "location.search === '?" +
              query +
              "' && !!window.demo?." +
              method +
              " && !!document.querySelector('#yomiri-prose-root p')",
          )
        )
          break;
        if (i === 149) throw Error(method + " mount timeout");
      }
      if (
        (await evaluate("window.demo." + method + "()")) !== "PASS" ||
        errors.length
      )
        throw Error(errors.join("\n") || method + " failed");
      console.log(method, "passed");
    }
  }
});
