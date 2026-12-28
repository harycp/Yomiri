import { useEffect, useRef, useState } from "react";
import { tr } from "../../lib/i18n";
import type { Note } from "../../lib/tauri";

export function UndoNote({ note, restore, dismiss }: {
  note: Note;
  restore: (note: Note) => Promise<void>;
  dismiss: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(false);
  const close = useRef(dismiss);
  useEffect(() => { close.current = dismiss; }, [dismiss]);
  useEffect(() => {
    if (busy || error) return;
    const timer = window.setTimeout(() => close.current(), 10000);
    return () => window.clearTimeout(timer);
  }, [busy, error]);
  return (
    <div role="status" className="hr-popover hr-fade-in fixed bottom-20 left-1/2 z-50 flex w-max max-w-[94%] -translate-x-1/2 items-center gap-2 rounded-2xl p-2 pl-4 text-xs">
      {error ? tr("Catatan gagal dipulihkan.") : tr("Catatan dihapus.")}
      <button type="button" className="hr-pill-btn" disabled={busy} onClick={async () => {
        setBusy(true);
        try {
          await restore({ ...note, deleted_at: null, updated_at: new Date().toISOString() });
          dismiss();
        } catch { setError(true); setBusy(false); }
      }}>{tr("Urungkan")}</button>
      <button type="button" disabled={busy} className="hr-icon-btn" onClick={dismiss} aria-label={tr("Tutup")}>×</button>
    </div>
  );
}
