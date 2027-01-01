import { replaceLibrary } from "../lib/tauri";
import { useTransfers } from "./useTransfers";
import { useUpdates } from "./useUpdates";
import { saveLibraryChanges, useYomiriStore } from "./useYomiriStore";

function canRestore() {
  const { openTabs, loading, importing, syncing } = useYomiriStore.getState();
  const updates = useUpdates.getState();
  return (
    !openTabs.length &&
    !loading &&
    !importing &&
    !syncing &&
    updates.phase === "idle" &&
    !updates.savingPrefs &&
    !useTransfers
      .getState()
      .jobs.some((job) => job.status === "waiting" || job.status === "running")
  );
}

const notice = "yomiri.restored";
export function takeRestoreNotice() {
  try {
    const restored = sessionStorage.getItem(notice) === "1";
    sessionStorage.removeItem(notice);
    return restored;
  } catch {
    return false;
  }
}

export function restoreLibrary(fileName: string | null) {
  return replaceLibrary(fileName, canRestore, saveLibraryChanges, () => {
    // Only a notice survives. Even a book with the same ID can now have
    // different contents, preferences, drafts and reading positions.
    try {
      sessionStorage.setItem(notice, "1");
    } catch {
      /* optional */
    }
    window.location.reload();
  });
}
