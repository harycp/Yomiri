// Apply native reader components to a fresh Tauri Android tree and to local builds.
import { readFileSync, writeFileSync, copyFileSync, mkdirSync } from "node:fs";
const app = new URL("../gen/android/app/src/main/", import.meta.url);
const folder = new URL("java/app/yomiri/reader/", app);
mkdirSync(folder, { recursive: true });
for (const file of ["MainActivity.kt", "ReaderAudioService.kt"])
  copyFileSync(new URL(file, import.meta.url), new URL(file, folder));
const manifest = new URL("AndroidManifest.xml", app);
let xml = readFileSync(manifest, "utf8");
if (!xml.includes("<application") || !xml.includes("</application>"))
  throw Error("Missing application");
for (const name of [
  "REQUEST_INSTALL_PACKAGES",
  "ACCESS_NETWORK_STATE",
  "FOREGROUND_SERVICE",
  "FOREGROUND_SERVICE_MEDIA_PLAYBACK",
]) {
  if (!xml.includes('"android.permission.' + name + '"'))
    xml = xml.replace(
      "<application",
      '<uses-permission android:name="android.permission.' +
        name +
        '" />\n    <application',
    );
}
if (!xml.includes("android.intent.action.TTS_SERVICE"))
  xml = xml.replace(
    "<application",
    '<queries><intent><action android:name="android.intent.action.TTS_SERVICE" /></intent></queries>\n    <application',
  );
if (!xml.includes(".ReaderAudioService"))
  xml = xml.replace(
    "</application>",
    '    <service android:name=".ReaderAudioService" android:exported="false" android:foregroundServiceType="mediaPlayback" />\n    </application>',
  );
writeFileSync(manifest, xml);
