import { create } from "zustand";
import { tr } from "../lib/i18n";
import { flushDrafts } from "../lib/noteDrafts";
import { flushReadingActivity } from "../lib/readingTracker";
import { canStage, releaseSummary, sessionForUpdate } from "../lib/updatePlan";
import { readingProgress, useYomiriStore } from "./useYomiriStore";
import {
  checkAppUpdates,
  discardUpdate,
  downloadUpdate,
  installUpdate,
  stageUpdate,
  updateContext,
  updatePreferences,
  type UpdateCheckResult,
  type UpdatePreferences,
  type UpdateContext,
} from "../lib/tauri";

type Phase =
  | "idle"
  | "checking"
  | "saving"
  | "downloading"
  | "cancelling"
  | "ready"
  | "installing";
interface State {
  phase: Phase;
  result: UpdateCheckResult | null;
  prefs: UpdatePreferences;
  context: UpdateContext | null;
  percent: number;
  message: string;
  later: boolean;
  whatsNew: string;
  savingPrefs: boolean;
}

export const useUpdates = create<State>(() => ({
  phase: "idle",
  result: null,
  context: null,
  percent: 0,
  message: "",
  later: false,
  whatsNew: "",
  savingPrefs: false,
  prefs: { check_on_settings: false, download: false, wifi_only: false },
}));
const get = useUpdates.getState;
const set = useUpdates.setState;
const library = useYomiriStore.getState;
let once: Promise<void> | undefined;
let visited = false;
let cancel: AbortController | undefined;
let checkedPre = false;

// Settings occupies the library tab. Remember the reader that preceded it.
let lastReader: string | null = null;
useYomiriStore.subscribe(({ activeTabId, openTabs }, previous) => {
  if (previous.activeTabId === activeTabId && previous.openTabs === openTabs)
    return;
  if (activeTabId !== "library") lastReader = activeTabId;
  if (!openTabs.some((tab) => tab.bookId === lastReader)) lastReader = null;
});

export function initializeUpdates() {
  return (once ??= (async () => {
    const [context, prefs] = await Promise.all([
      updateContext(),
      updatePreferences(),
    ]);
    set({ context, prefs, whatsNew: context?.notes ?? "" });
    // This is only called after startup and App Lock have finished.
    if (!context?.books.length) return;
    const initialNav = library().activeNav;
    for (const id of context.books) {
      if (library().books.some((b) => b.id === id && !b.deleted_at))
        await library().openBookInTab(id, true);
    }
    // Do not steal focus if the reader navigated while the tabs were opening.
    const current = library();
    if (current.activeNav === initialNav && current.activeTabId === "library") {
      const active =
        current.openTabs.find((t) => t.bookId === context.active_book) ??
        current.openTabs.at(-1);
      if (active) current.setActiveTab(active.bookId);
    }
    void current.refreshLibrary();
  })().catch(() => set({ message: tr("Pembaruan belum bisa disiapkan.") })));
}

export async function savePreference(patch: Partial<UpdatePreferences>) {
  if (get().savingPrefs) return;
  set({ savingPrefs: true });
  try {
    set({ prefs: await updatePreferences({ ...get().prefs, ...patch }) });
  } catch {
    set({ message: tr("Pengaturan gagal disimpan.") });
  } finally {
    set({ savingPrefs: false });
  }
}

export async function visitUpdates() {
  await initializeUpdates();
  if (visited || library().activeNav !== "settings") return;
  visited = true;
  if (get().prefs.check_on_settings && !get().result) await checkUpdates(true);
}

export async function checkUpdates(automatic = false) {
  if (get().phase !== "idle") return;
  set({ phase: "checking", message: "", result: null, later: false });
  try {
    checkedPre = library().settings.update_channel === "prerelease";
    const result = await checkAppUpdates(checkedPre);
    const skipped =
      library().settings.skipped_update_version === result.latest_version;
    set({ phase: "idle", result, later: skipped || !result.has_update });
    if (
      get().prefs.download &&
      !skipped &&
      canStage(result, get().context?.extension ?? "")
    )
      await fetchUpdate();
    else if (automatic && skipped) set({ message: tr("Versi ini dilewati.") });
  } catch {
    set({
      phase: "idle",
      message: tr("Gagal memeriksa rilis. Periksa koneksi dan akses jaringan."),
    });
  }
}

export async function fetchUpdate() {
  const { result, prefs, phase, context } = get();
  if (
    !result ||
    phase !== "idle" ||
    !canStage(result, context?.extension ?? "")
  )
    return;
  const controller = new AbortController();
  cancel = controller;
  set({ phase: "downloading", percent: 0, later: false, message: "" });
  try {
    await stageUpdate(
      result.latest_version,
      checkedPre,
      prefs.wifi_only,
      (percent) => {
        if (cancel === controller) set({ percent });
      },
      controller.signal,
    );
    if (!controller.signal.aborted) set({ phase: "ready", percent: 100 });
  } catch (err) {
    if (!controller.signal.aborted)
      set({ phase: "idle", message: problem(err) });
  } finally {
    if (cancel === controller) cancel = undefined;
  }
}

function problem(err: unknown) {
  switch (String(err)) {
    case "wifi":
      return tr("Sambungkan ke Wi-Fi lalu coba lagi.");
    case "cache":
      return tr("Periksa ruang kosong lalu coba lagi.");
    case "signature_missing":
    case "signature_invalid":
      return tr(
        "Keaslian paket tidak dapat diverifikasi. Instalasi dibatalkan.",
      );
    case "snapshot":
      return tr("Titik pemulihan gagal dibuat. Instalasi dibatalkan.");
    case "install_failed":
      return tr(
        "Pemasang tidak dapat dibuka. Coba lagi atau simpan paket manual.",
      );
    default:
      return tr("Pembaruan gagal. Periksa koneksi, izin, dan ruang kosong.");
  }
}

export async function cancelUpdate() {
  if (!["downloading", "ready"].includes(get().phase)) return;
  cancel?.abort();
  set({ phase: "cancelling" });
  try {
    await discardUpdate();
    set({
      phase: "idle",
      percent: 0,
      message: tr("Unduhan dibatalkan."),
      later: true,
    });
  } catch {
    set({ phase: "idle", message: tr("Pembaruan belum bisa disiapkan.") });
  }
}

function busyBeforeInstall() {
  const { syncing, importing, activeTabId, activeNav } = library();
  return (
    syncing ||
    importing ||
    activeTabId !== "library" ||
    activeNav !== "settings"
  );
}

export async function installReady() {
  const { phase, result } = get();
  if (!result || phase !== "ready") return;
  if (busyBeforeInstall()) {
    set({ message: tr("Tunggu hingga impor dan sinkronisasi selesai.") });
    return;
  }
  set({ phase: "installing", message: "" });
  try {
    await Promise.all([
      flushDrafts(true),
      flushReadingActivity(true),
      readingProgress.beforeUpdate(),
    ]);
  } catch {
    set({
      phase: "ready",
      message: tr("Ada perubahan yang belum tersimpan. Instalasi ditunda."),
    });
    return;
  }
  try {
    if (busyBeforeInstall()) {
      set({
        phase: "ready",
        message: tr("Tunggu hingga impor dan sinkronisasi selesai."),
      });
      return;
    }
    const { books, activeBook } = sessionForUpdate(
      library().openTabs.map((t) => t.bookId),
      lastReader,
    );
    const resultCode = await installUpdate(
      result.latest_version,
      books,
      activeBook,
      releaseSummary(result.release_notes) || result.release_name.slice(0, 160),
    );
    set({
      phase: "ready",
      message:
        resultCode === "permission"
          ? tr(
              "Izinkan Yomiri memasang aplikasi, lalu kembali dan ketuk Pasang lagi.",
            )
          : tr("Ikuti petunjuk pemasangan di perangkat Anda."),
    });
  } catch (err) {
    set({ phase: "ready", message: problem(err) });
  }
}

export async function saveManually(ext: string) {
  const { result, phase } = get();
  if (!result || phase !== "idle") return;
  set({ phase: "saving", percent: 0, message: "" });
  try {
    const saved = await downloadUpdate(
      result.latest_version,
      ext,
      checkedPre,
      (percent) => set({ percent }),
    );
    set({
      message: saved
        ? tr(
            "SHA-256 cocok. Buka installer yang Anda simpan untuk melanjutkan.",
          )
        : tr("Unduhan dibatalkan."),
    });
  } catch (err) {
    set({ message: problem(err) });
  } finally {
    set({ phase: "idle" });
  }
}
