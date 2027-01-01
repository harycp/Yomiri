// Local opt-in benchmark. No production vault, account or remote service.
import { execFileSync } from "node:child_process";
import { appendFileSync } from "node:fs";
import { cpus, totalmem, platform, release } from "node:os";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { withReaderBrowser } from "./readerBrowser.mjs";

const ui = path.resolve(import.meta.dirname, "..");
const production = process.argv.includes("--production");
const sequential = process.argv.includes("--sequential");
const base = process.argv.includes("--baseline");
const minutes = Number(process.env.YOMIRI_SOAK_MINUTES ?? 0);
const count = Number(process.env.YOMIRI_STEPS ?? 200);
if (
  !Number.isInteger(minutes) ||
  minutes < 0 ||
  minutes > 720 ||
  !Number.isInteger(count) ||
  count < 1 ||
  count > 100000
)
  throw Error("Invalid duration or step count");
const label = base ? "v0.5.0" : "working-tree";
function record(event, data) {
  const line = JSON.stringify({
    time: new Date().toISOString(),
    label,
    event,
    ...data,
  });
  console.log(line);
  if (process.env.YOMIRI_LOG)
    appendFileSync(process.env.YOMIRI_LOG, line + "\n");
}

// Use tracked sources directly. Never check out files over the working tree.
function baseline() {
  const git = (args, input) =>
    execFileSync("git", args, {
      cwd: ui,
      input,
      maxBuffer: 32 * 1024 * 1024,
      windowsHide: true,
    });
  if (git(["diff", "--name-only", "v0.5.0", "--", "pnpm-lock.yaml"]).length)
    throw Error("Dependency lock differs");
  const paths = git([
    "ls-tree",
    "-r",
    "--name-only",
    "v0.5.0",
    "--",
    "src",
    "package.json",
  ])
    .toString()
    .trim()
    .split("\n");
  const input = paths.map((p) => "v0.5.0:apps/ui/" + p + "\n").join("");
  const output = git(["cat-file", "--batch"], input);
  const files = new Map();
  let offset = 0;
  for (const file of paths) {
    const end = output.indexOf(10, offset);
    const size = Number(output.toString("utf8", offset, end).split(" ")[2]);
    if (!Number.isInteger(size)) throw Error("Missing baseline file " + file);
    files.set(file, output.toString("utf8", end + 1, end + 1 + size));
    offset = end + size + 2;
  }
  return {
    name: "yomiri-baseline",
    enforce: "pre",
    load(id) {
      const file = path.relative(ui, id.split("?")[0]).replaceAll("\\", "/");
      if (!file.startsWith("src/") && file !== "package.json") return null;
      if (!files.has(file)) throw Error("Not present in v0.5.0: " + file);
      if (id.includes("?raw"))
        return "export default " + JSON.stringify(files.get(file));
      return files.get(file);
    },
  };
}

function systemSample(pid) {
  if (process.platform !== "win32") return {};
  // Restrict process counters to the test browser's own process tree.
  const script = `
 $rows=Get-CimInstance Win32_Process -Filter "Name='chrome.exe'" -Property ProcessId,ParentProcessId,WorkingSetSize,UserModeTime,KernelModeTime
 $ids=@(${pid})
 do {
   $next=@($rows | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | ForEach-Object { $_.ProcessId })
   $ids+=$next
 } while($next.Count)
 $rss=0.0
 $cpu=0.0
 foreach($row in $rows){if($row.ProcessId -in $ids){$rss+=$row.WorkingSetSize;$cpu+=$row.UserModeTime+$row.KernelModeTime}}
 $b=Get-CimInstance Win32_Battery | Select-Object -First 1
 @{workingSetMiB=[math]::Round($rss/1MB,1);liveCpuSeconds=[math]::Round($cpu/1e7,2);battery=$b.EstimatedChargeRemaining;power=$b.BatteryStatus}|ConvertTo-Json -Compress`;
  return JSON.parse(
    execFileSync(
      "powershell.exe",
      ["-NoProfile", "-NonInteractive", "-Command", script],
      { windowsHide: true, timeout: 20000, encoding: "utf8" },
    ),
  );
}

function summary(times) {
  const rows = times.slice().sort((a, b) => a - b);
  const p = (f) => Number(rows[Math.ceil(f * rows.length) - 1].toFixed(1));
  return {
    samples: rows.length,
    medianMs: p(0.5),
    p95Ms: p(0.95),
    p99Ms: p(0.99),
  };
}

await withReaderBrowser(
  async ({ call, evaluate, port, errors, pid }) => {
    const resize = (wide) =>
      call("Emulation.setDeviceMetricsOverride", {
        width: wide ? 820 : 390,
        height: wide ? 390 : 820,
        mobile: true,
        deviceScaleFactor: 2,
      });
    await resize(false);
    const chrome = (await call("Browser.getVersion")).product;
    await call("Performance.enable");
    await call("Page.navigate", {
      url:
        "http://127.0.0.1:" +
        port +
        "/tests/endurance.browser.html" +
        (process.argv.includes("--lifecycle") ? "?numbered" : ""),
    });
    for (let i = 0; i < 200; i++) {
      await sleep(100);
      if (errors.length) throw Error(errors.join("\n"));
      if (await evaluate("!!window.firstPage")) break;
      if (i === 199) throw Error("Reader not mounted");
    }
    const initial = await evaluate("window.firstPage");
    record("open", {
      ...initial,
      chrome,
      production,
      minutes,
      sequential: sequential || minutes > 0,
      os: platform() + " " + release(),
      cpu: cpus()[0].model,
      ramMiB: Math.round(totalmem() / 1048576),
    });
    const reusable = await evaluate(
      "typeof CanvasRenderingContext2D.prototype.reset === 'function'",
    );
    let expectedAllocations = 1;
    async function sample(step, index, times) {
      const page = await evaluate("window.checkPage(" + index + ")");
      if (
        !base &&
        !minutes &&
        !process.argv.includes("--lifecycle") &&
        page.allocations !== expectedAllocations
      ) {
        throw Error(
          "Unexpected page canvas allocations: " +
            page.allocations +
            " after " +
            step +
            " turns",
        );
      }
      const heap = await call("Runtime.getHeapUsage");
      const metrics = Object.fromEntries(
        (await call("Performance.getMetrics")).metrics.map((m) => [
          m.name,
          m.value,
        ]),
      );
      record("sample", {
        step,
        ...page,
        ...(times.length ? summary(times) : {}),
        heapMiB: Math.round(heap.usedSize / 1048576),
        nodes: metrics.Nodes,
        taskSeconds: metrics.TaskDuration,
        ...systemSample(pid),
      });
    }
    await sample(0, 0, []);
    if (process.argv.includes("--lifecycle")) {
      await call("Network.enable");
      const network = (offline) =>
        call("Network.emulateNetworkConditions", {
          offline,
          latency: 0,
          downloadThroughput: -1,
          uploadThroughput: -1,
        });
      await network(true);
      try {
        await evaluate("window.turnPage(48)");
        await sample(1, 48, []);
        await resize(true);
        await sleep(800);
        await sample(2, 48, []);
        const { targetInfo } = await call("Target.getTargetInfo");
        const other = await call("Target.createTarget", { url: "about:blank" });
        try {
          await call("Target.activateTarget", other);
          await sleep(800);
          if (!(await evaluate("document.hidden")))
            throw Error("Reader still visible");
        } finally {
          await call("Target.activateTarget", {
            targetId: targetInfo.targetId,
          });
          await call("Target.closeTarget", other);
        }
        await resize(false);
        await sleep(800);
        if (await evaluate("document.hidden || navigator.onLine"))
          throw Error("Unexpected lifecycle state");
        await sample(3, 48, []);
        await evaluate("window.turnPage(49)");
        await sample(4, 49, []);
        // Change pages before the previous raster or text stream can finish.
        await evaluate("window.scrubPages()");
        await sleep(850);
        await sample(5, 48, []);
      } finally {
        await network(false);
      }
      if (errors.length) throw Error(errors.join("\n"));
      record("lifecycle-pass", {});
      return;
    }
    const times = [];
    const start = performance.now();
    let last = start,
      step = 0,
      index = 0,
      activeMs = 0;
    while (minutes ? activeMs < minutes * 60000 : step < count) {
      const now = performance.now();
      if (now - last > 60000) record("gap", { seconds: (now - last) / 1000 });
      else activeMs += now - last;
      last = now;
      const wasLandscape = index % 5 === 2;
      index = (index + (minutes || sequential ? 1 : 59)) % 240;
      // Only the landscape pages in this fixture need a different backing size.
      if (!reusable || wasLandscape !== (index % 5 === 2))
        expectedAllocations++;
      times.push(await evaluate("window.turnPage(" + index + ")"));
      step++;
      if (errors.length) throw Error(errors.join("\n"));
      if (step % (minutes ? 60 : 50) === 0) {
        await sample(step, index, times.slice(-(minutes ? 60 : 50)));
      }
      await sleep(minutes ? 5000 : sequential ? 650 : 120);
    }
    await sample(step, index, times);
    if (errors.length) throw Error(errors.join("\n"));
    record("pass", {
      step,
      activeMs,
      elapsedMs: performance.now() - start,
      ...summary(times),
    });
  },
  base ? [baseline()] : [],
  production,
);
