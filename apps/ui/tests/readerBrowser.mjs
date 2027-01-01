// End-to-end checks against the real reader and PDF worker, using only synthetic books.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { build, createServer, preview } from "vite";

const chrome =
  process.env.CHROME_PATH ||
  (process.platform === "win32"
    ? path.join(
        process.env.ProgramFiles,
        "Google/Chrome/Application/chrome.exe",
      )
    : "google-chrome");
export async function withReaderBrowser(
  test,
  plugins = [],
  production = false,
) {
  const config = {
    plugins,
    root: path.resolve(import.meta.dirname, ".."),
    server: {
      host: "127.0.0.1",
      port: 0,
      strictPort: false,
      open: false,
      hmr: false,
    },
    logLevel: "error",
  };
  let server;
  const profile = await mkdtemp(path.join(tmpdir(), "yomiri-test-"));
  let browser, socket;
  let requestId = 0;
  const callbacks = new Map();
  const errors = [];

  async function bounded(promise, context) {
    let timer;
    try {
      return await Promise.race([
        promise,
        new Promise((_, reject) => {
          timer = setTimeout(() => reject(Error("Timeout " + context)), 45000);
        }),
      ]);
    } finally {
      clearTimeout(timer);
    }
  }

  function call(method, params = {}) {
    const id = ++requestId;
    return bounded(
      new Promise((resolve, reject) => {
        callbacks.set(id, { resolve, reject });
        socket.send(JSON.stringify({ id, method, params }));
      }),
      method,
    ).finally(() => callbacks.delete(id));
  }

  async function evaluate(expression) {
    const result = await call("Runtime.evaluate", {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (result.exceptionDetails)
      throw Error(
        result.exceptionDetails.exception?.description ??
          result.exceptionDetails.text,
      );
    return result.result.value;
  }

  try {
    if (production) {
      // Compile a single test entry in a disposable directory. Never replace
      // the application dist or serve the browser profile.
      const outDir = path.join(profile, "bundle");
      await build({
        ...config,
        build: {
          outDir,
          emptyOutDir: false,
          rollupOptions: {
            input: path.resolve(import.meta.dirname, "endurance.browser.html"),
          },
        },
      });
      server = await preview({
        root: config.root,
        logLevel: "error",
        build: { outDir },
        preview: { host: "127.0.0.1", port: 0, strictPort: false, open: false },
      });
    } else {
      server = await createServer(config);
      await server.listen();
    }
    const port = server.httpServer.address().port;
    browser = spawn(
      chrome,
      [
        "--user-data-dir=" + profile,
        "--headless=new",
        "--disable-background-networking",
        "--no-default-browser-check",
        "--no-first-run",
        "--remote-debugging-port=0",
        "about:blank",
      ],
      { windowsHide: true, stdio: ["ignore", "ignore", "pipe"] },
    );
    const debugPort = await bounded(
      new Promise((resolve, reject) => {
        browser.once("error", reject);
        browser.once("exit", (code) => reject(Error("Chrome exited " + code)));
        browser.stderr.on("data", (data) => {
          const found = String(data).match(
            /DevTools listening on ws:\/\/127\.0\.0\.1:(\d+)/,
          );
          if (found) resolve(found[1]);
        });
      }),
      "starting Chrome",
    );
    const tabs = await (
      await fetch("http://127.0.0.1:" + debugPort + "/json/list")
    ).json();
    socket = new WebSocket(
      tabs.find((tab) => tab.type === "page").webSocketDebuggerUrl,
    );
    await bounded(once(socket, "open"), "connecting to Chrome");
    socket.onmessage = (event) => {
      const { id, result, error, method, params } = JSON.parse(event.data);
      if (method === "Runtime.exceptionThrown")
        errors.push(
          params.exceptionDetails.exception?.description ??
            params.exceptionDetails.text,
        );
      if (method === "Runtime.consoleAPICalled" && params.type === "error")
        errors.push(params.args.map((a) => a.value ?? a.description).join(" "));
      if (error) callbacks.get(id)?.reject(Error(error.message));
      else callbacks.get(id)?.resolve(result);
    };
    await call("Runtime.enable");
    await test({ call, evaluate, errors, port, pid: browser.pid });
  } finally {
    if (socket?.readyState === WebSocket.OPEN) {
      socket.send(JSON.stringify({ id: ++requestId, method: "Browser.close" }));
      socket.close();
    }
    if (browser?.pid && browser.exitCode === null) {
      await Promise.race([
        once(browser, "exit"),
        sleep(4000, null, { ref: false }),
      ]);
      if (browser.exitCode === null) browser.kill();
    }
    await server?.close();
    await rm(profile, {
      recursive: true,
      force: true,
      maxRetries: 8,
      retryDelay: 300,
    });
  }
}
