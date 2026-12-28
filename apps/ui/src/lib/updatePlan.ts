import type { UpdateCheckResult } from "./tauri";

export function updateFile(version: string, ext: string) {
  const suffix = { exe: "_x64-setup.exe", msi: "_x64.msi", apk: "_arm64.apk" }[
    ext
  ];
  return suffix ? "Yomiri_" + version + suffix : "";
}

export function canStage(result: UpdateCheckResult, extension: string) {
  const name = updateFile(result.latest_version, extension);
  return !!(
    result.has_update &&
    name &&
    result.downloads.includes(name) &&
    (extension === "apk" || result.downloads.includes(name + ".sig"))
  );
}

export function releaseSummary(notes: string) {
  // The GitHub description begins with installation instructions.
  const changes = notes.split(/^## What's in v[^\n]*\n/m).at(-1) ?? "";
  return changes
    .split("[Privacy and permissions]")[0]
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/^#{1,6}\s+/gm, "")
    .replace(/\*\*/g, "")
    .trim()
    .slice(0, 3600);
}

// Keep open tabs in order, including the last reader even in a large session.
export function sessionForUpdate(ids: string[], lastReader: string | null) {
  const activeBook = lastReader && ids.includes(lastReader) ? lastReader : null;
  const books = ids.slice(-32);
  if (activeBook && !books.includes(activeBook)) books[0] = activeBook;
  return { books, activeBook };
}
