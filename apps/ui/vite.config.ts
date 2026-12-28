import { readFileSync, readdirSync } from "node:fs";
import { resolve } from "node:path";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// Bundle only the data files the offline workers need, with stable relative URLs.
// The development server exposes exactly the same allowlist as the release build.
function readerAssets(): Plugin {
  const assets = new Map<string, string>();
  const modules = resolve(__dirname, "node_modules");
  for (const dir of ["cmaps", "standard_fonts", "wasm", "iccs"]) {
    const path = resolve(modules, "pdfjs-dist", dir);
    for (const file of readdirSync(path)) {
      if (!file.startsWith("quickjs"))
        assets.set("pdf/" + dir + "/" + file, resolve(path, file));
    }
  }
  for (const lang of ["ind", "eng"]) {
    const file = lang + ".traineddata.gz";
    assets.set(
      "ocr/" + file,
      resolve(modules, "@tesseract.js-data", lang, "4.0.0_best_int", file),
    );
  }
  assets.set(
    "ocr/worker.min.js",
    resolve(modules, "tesseract.js/dist/worker.min.js"),
  );
  assets.set(
    "ocr/core.js",
    resolve(modules, "tesseract.js-core/tesseract-core-lstm.wasm.js"),
  );
  for (const pkg of ["tesseract.js", "tesseract.js-core"])
    assets.set(
      "ocr/" + pkg + ".LICENSE",
      resolve(modules, pkg, pkg === "tesseract.js" ? "LICENSE.md" : "LICENSE"),
    );
  return {
    name: "yomiri-reader-assets",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const path = assets.get(req.url?.split("?")[0].slice(1) ?? "");
        if (!path) return next();
        res.setHeader(
          "Content-Type",
          path.endsWith(".js")
            ? "application/javascript"
            : path.endsWith(".wasm")
              ? "application/wasm"
              : "application/octet-stream",
        );
        res.end(readFileSync(path));
      });
    },
    generateBundle() {
      for (const [fileName, path] of assets)
        this.emitFile({ type: "asset", fileName, source: readFileSync(path) });
    },
  };
}

export default defineConfig({
  plugins: [react(), tailwindcss(), readerAssets()],
  // Discover both optional conversions during dev startup. Otherwise Vite
  // can restart the page while the first conversion is in progress.
  optimizeDeps: { include: ["opencc-js/cn2t", "opencc-js/t2cn"] },
  clearScreen: false,
  server: {
    host: "127.0.0.1",
    port: 1420,
    strictPort: true,
  },
});
