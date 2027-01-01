import { useEffect, useRef, useState } from "react";
import { tr } from "../../lib/i18n";

/** A literal, per-book display rule, reversible from the typography inspector. */
export function PdfCorrection({
  original,
  onClose,
  onSave,
}: {
  original: string;
  onClose: () => void;
  onSave: (replacement: string) => Promise<void>;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [value, setValue] = useState(original);
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const el = dialog.current!;
    el.showModal();
    return () => el.close();
  }, []);
  return (
    <dialog
      ref={dialog}
      aria-labelledby="hr-pdf-correction"
      className="hr-card m-auto w-[min(26rem,92vw)] rounded-2xl p-5"
      style={{ color: "var(--hr-text)" }}
      onCancel={(event) => {
        event.preventDefault();
        if (!saving) onClose();
      }}
      onKeyDown={(event) => event.stopPropagation()}
    >
      <form
        className="flex flex-col gap-3"
        onSubmit={async (event) => {
          event.preventDefault();
          if (saving || !value.trim() || value === original) return;
          setSaving(true);
          try {
            await onSave(value);
          } catch {
            setFailed(true);
            setSaving(false);
          }
        }}
      >
        <h2 id="hr-pdf-correction" className="font-semibold">
          {tr("Koreksi teks")}
        </h2>
        <p className="text-sm" style={{ color: "var(--hr-text-muted)" }}>
          {tr(
            "Ganti tampilan teks yang sama di buku ini. Kelola koreksi di aturan teks.",
          )}
        </p>
        <textarea
          autoFocus
          className="hr-input"
          rows={3}
          maxLength={512}
          aria-label={tr("Teks pengganti")}
          value={value}
          onChange={(e) => setValue(e.target.value)}
        />
        {failed && <p role="alert">{tr("Koreksi belum tersimpan.")}</p>}
        <div className="flex justify-end gap-2">
          <button
            type="button"
            disabled={saving}
            className="hr-btn-ghost"
            onClick={onClose}
          >
            {tr("Batal")}
          </button>
          <button
            type="submit"
            disabled={saving || !value.trim() || value === original}
            className="hr-btn-primary"
          >
            {tr("Simpan")}
          </button>
        </div>
      </form>
    </dialog>
  );
}
