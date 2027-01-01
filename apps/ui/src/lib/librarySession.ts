// Only one library can be active in a WebView. On a successful replacement,
// keep the old WebView sealed until a fresh bootstrap has loaded the new DB.
export function createLibrarySession() {
  let phase: "idle" | "saving" | "replacing" | "reloading" = "idle";
  let active = 0;
  let closing = false;
  const listeners = new Set<() => void>();
  function setPhase(next: typeof phase) {
    phase = next;
    for (const notify of listeners) notify();
  }
  const busy = () => phase !== "idle";
  function subscribe(notify: () => void) {
    listeners.add(notify);
    return () => {
      listeners.delete(notify);
    };
  }

  // Includes asynchronous IPC already issued by a view that has unmounted.
  async function command<T>(send: () => Promise<T>): Promise<T> {
    if (phase === "replacing" || phase === "reloading")
      throw Error("library_replacing");
    active++;
    try {
      return await send();
    } finally {
      active--;
    }
  }

  async function allowClose(
    save: () => Promise<void>,
    confirmDiscard: () => boolean,
  ) {
    if (busy() || closing) return false;
    closing = true;
    try {
      await save();
      return true;
    } catch {
      return confirmDiscard();
    } finally {
      closing = false;
    }
  }

  async function restore(
    canStart: () => boolean,
    save: () => Promise<void>,
    replace: () => Promise<boolean>,
    reload: () => void,
  ): Promise<"busy" | "unsaved" | "cancelled" | "restored"> {
    if (busy() || closing || !canStart()) return "busy";
    setPhase("saving");
    let committed = false;
    try {
      try {
        await save();
      } catch {
        return "unsaved";
      }
      // Do not await between the final check and taking exclusive access.
      if (active || !canStart()) return "busy";
      setPhase("replacing");
      if (!(await replace())) return "cancelled";
      committed = true;
      setPhase("reloading");
      try {
        reload();
      } catch {
        // The database already changed. The sealed screen offers a manual
        // reload if navigation is unavailable or the WebView ignores it.
      }
      return "restored";
    } finally {
      // Cancellation or a rejected restore retains all old state and queues.
      if (!committed) setPhase("idle");
    }
  }
  return { busy, currentPhase: () => phase, subscribe, command, allowClose, restore };
}

export const librarySession = createLibrarySession();
