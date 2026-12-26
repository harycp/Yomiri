// Regenerate native icons and the inline logo used by the Gateway mailer.
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const ui = fileURLToPath(new URL("../", import.meta.url));
const desktop = join(ui, "../desktop");
const cache = join(ui, "node_modules/.cache/yomiri-icons");
mkdirSync(cache, { recursive: true });

const cli = join(ui, "node_modules/@tauri-apps/cli/tauri.js");
const mark = readFileSync(join(ui, "src/assets/brand/yomiri-mark-light.svg"), "utf8");
const ivory = "#F6F1E6";
const wrap = (content) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="280" height="280" viewBox="0 0 280 280">${content}</svg>`;
const centeredStamp = (scale) =>
  `<g transform="translate(140 140) scale(${scale}) translate(-140 -140)">${mark}</g>`;

// Keep the paper gradient inside the PNG. Automatic dark mode can invert flat
// icons in email clients that strip the logo's color-scheme style.
const mail = wrap(`
  <defs>
    <linearGradient id="mailPaper" x2="100%" y2="100%">
      <stop offset="0" stop-color="#FFFDF8"/>
      <stop offset="1" stop-color="#E1CBAE"/>
    </linearGradient>
  </defs>
  <rect width="280" height="280" fill="url(#mailPaper)"/>
  ${mark}
`);
writeFileSync(join(cache, "mail.svg"), mail);
execFileSync(process.execPath, [
  cli, "icon", join(cache, "mail.svg"), "-o", cache, "--png", "180",
], { cwd: cache, stdio: "inherit" });
cpSync(join(cache, "180x180.png"), join(ui, "../../crates/yomiri-server/src/pkg/mailer/yomiri-mark.png"));
if (process.argv.includes("--mail-only")) process.exit(0);

// The tilted stamp spans 224 units on a 280-unit canvas. Fit its diagonal
// inside Android's 66/108 adaptive safe circle, including the perforations.
writeFileSync(join(cache, "app.svg"), mark);
writeFileSync(join(cache, "foreground.svg"), wrap(centeredStamp(0.53)));
writeFileSync(join(cache, "icons.json"), JSON.stringify({
  default: "app.svg",
  android_fg: "foreground.svg",
  bg_color: ivory,
}));

const output = join(cache, "out");
execFileSync(process.execPath, [
  cli,
  "icon", join(cache, "icons.json"), "-o", output,
], { cwd: cache, stdio: "inherit" });

const android = join(output, "android");
// Tauri crops the default square artwork for legacy round launchers.
// Render a smaller stamp on an ivory disc so all four corners survive.
const round = join(cache, "round.svg");
writeFileSync(round, wrap(
  `<circle cx="140" cy="140" r="140" fill="${ivory}"/>${centeredStamp(0.84)}`,
));
const densities = { mdpi: 48, hdpi: 72, xhdpi: 96, xxhdpi: 144, xxxhdpi: 192 };
execFileSync(process.execPath, [
  cli, "icon", round, "-o", cache,
  ...Object.values(densities).flatMap((size) => ["--png", String(size)]),
], { cwd: cache, stdio: "inherit" });
for (const [density, size] of Object.entries(densities)) {
  cpSync(join(cache, `${size}x${size}.png`), join(android, `mipmap-${density}`, "ic_launcher_round.png"));
}

cpSync(output, join(desktop, "icons"), {
  recursive: true,
  filter: (source) => source !== android,
});
const resources = join(desktop, "gen/android/app/src/main/res");
if (existsSync(resources)) cpSync(android, resources, { recursive: true });
