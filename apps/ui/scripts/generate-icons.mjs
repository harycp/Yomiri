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
  `<svg xmlns="http://www.w3.org/2000/svg" width="1254" height="1254" viewBox="0 0 1254 1254">${content}</svg>`;

// Keep the paper gradient inside the PNG. Automatic dark mode can invert flat
// icons in email clients that strip the logo's color-scheme style.
const mail = wrap(`
  <defs>
    <linearGradient id="paper" x2="100%" y2="100%">
      <stop offset="0" stop-color="#FFFDF8"/>
      <stop offset="1" stop-color="#E1CBAE"/>
    </linearGradient>
  </defs>
  <rect width="1254" height="1254" fill="url(#paper)"/>
  ${mark}
`);
writeFileSync(join(cache, "mail.svg"), mail);
execFileSync(process.execPath, [
  cli, "icon", join(cache, "mail.svg"), "-o", cache, "--png", "180",
], { cwd: cache, stdio: "inherit" });
cpSync(join(cache, "180x180.png"), join(ui, "../../crates/yomiri-server/src/pkg/mailer/yomiri-mark.png"));
if (process.argv.includes("--mail-only")) process.exit(0);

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
  cli,
  "icon", join(cache, "icons.json"), "-o", output,
], { cwd: cache, stdio: "inherit" });

const android = join(output, "android");
cpSync(output, join(desktop, "icons"), {
  recursive: true,
  filter: (source) => source !== android,
});
const resources = join(desktop, "gen/android/app/src/main/res");
if (existsSync(resources)) cpSync(android, resources, { recursive: true });
