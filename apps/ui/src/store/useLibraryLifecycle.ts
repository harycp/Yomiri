import { useEffect, useSyncExternalStore } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { librarySession } from "../lib/librarySession";
import { releaseIdleResources } from "../lib/pdfRetention";
import { tr } from "../lib/i18n";
import { isTauriRuntime } from "../lib/tauri";
import { flushBackgroundChanges, saveLibraryChanges } from "./useYomiriStore";

/** Soft saves on focus loss, strict saves before closing the Windows host. */
export function useLibraryLifecycle(platform: string | undefined) {
  const phase = useSyncExternalStore(
    librarySession.subscribe,
    librarySession.currentPhase,
  );
  useEffect(() => {
    const flush = () => {
      if (!librarySession.busy()) {
        void flushBackgroundChanges();
      }
    };
    const hide = () => {
      flush();
      releaseIdleResources();
    };
    const onVisibility = () => {
      if (document.hidden) hide();
    };
    document.addEventListener("visibilitychange", onVisibility);
    window.addEventListener("pagehide", hide);
    window.addEventListener("blur", flush);
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("pagehide", hide);
      window.removeEventListener("blur", flush);
    };
  }, []);

  // Tauri waits for this promise before destroying the desktop WebView.
  useEffect(() => {
    if (!isTauriRuntime() || platform !== "windows") return;
    const listener = getCurrentWindow().onCloseRequested(async (event) => {
      const allowed = await librarySession.allowClose(saveLibraryChanges, () =>
        window.confirm(
          tr(
            "Sebagian perubahan belum tersimpan. Tutup aplikasi dan buang perubahan itu?",
          ),
        ),
      );
      if (!allowed || librarySession.busy()) event.preventDefault();
    });
    return () => {
      void listener.then((unlisten) => unlisten());
    };
  }, [platform]);

  return phase;
}
