// Regenerate native icons from the same light SVG used by the workspace.
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const ui = fileURLToPath(new URL("../", import.meta.url));
const desktop = join(ui, "../desktop");
const cache = join(ui, "node_modules/.cache/yomiri-icons");
mkdirSync(cache, { recursive: true });

const mark = readFileSync(join(ui, "src/assets/brand/yomiri-mark-light.svg"), "utf8");
const ivory = "#F6F1E6";
const wrap = (content) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="1254" height="1254" viewBox="0 0 1254 1254">${content}</svg>`;
const tile = `<rect x="12" y="12" width="1230" height="1230" rx="275" fill="${ivory}" stroke="#D9D0BE" stroke-width="12"/>`;
writeFileSync(join(cache, "app.svg"), wrap(tile + mark));
// Keep the portrait inside the safe area of Android launcher masks.
writeFileSync(join(cache, "foreground.svg"), wrap(
  `<g transform="translate(213.18 213.18) scale(0.66)">${mark}</g>`,
));
writeFileSync(join(cache, "icons.json"), JSON.stringify({
  default: "app.svg",
  android_fg: "foreground.svg",
  bg_color: ivory,
}));

const output = join(cache, "out");
execFileSync(process.execPath, [
  join(ui, "node_modules/@tauri-apps/cli/tauri.js"),
  "icon", join(cache, "icons.json"), "-o", output,
], { cwd: cache, stdio: "inherit" });

const android = join(output, "android");
cpSync(output, join(desktop, "icons"), {
  recursive: true,
  filter: (source) => source !== android,
});
const resources = join(desktop, "gen/android/app/src/main/res");
if (existsSync(resources)) cpSync(android, resources, { recursive: true });
