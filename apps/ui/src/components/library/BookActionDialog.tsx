import { useEffect, useRef, useState } from "react";
import { countLabel, tr } from "../../lib/i18n";
import type { Book } from "../../lib/tauri";
import { applyBookAction, type BookAction } from "../../store/bookActions";
import { useYomiriStore } from "../../store/useYomiriStore";

export type ActionKind = BookAction["kind"];

export function BookActionDialog({
  books,
  kind,
  source,
  close,
}: {
  books: Book[];
  kind: ActionKind;
  source?: string;
  close: (failed?: Set<string>) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const shelves = useYomiriStore((s) => s.shelves);
  const destinations = shelves.filter((s) => s.id !== source);
  const [destination, setDestination] = useState(destinations[0]?.id ?? "");
  const [move, setMove] = useState(!!source);
  const [done, setDone] = useState<number | null>(null);
  const [error, setError] = useState(false);
  const busy = done !== null;
  const title = {
    trash: tr("Pindahkan ke Sampah"),
    restore: tr("Pulihkan"),
    purge: tr("Hapus Permanen"),
    shelf: tr("Kelola rak"),
    remove: tr("Keluarkan dari rak"),
  }[kind];

  useEffect(() => {
    const el = dialog.current!;
    el.showModal();
    return () => el.close();
  }, []);

  async function submit() {
    if (busy) return;
    let action: BookAction;
    if (kind === "shelf") {
      if (!destinations.some((s) => s.id === destination)) return;
      action = { kind, destination, source: move ? source : undefined };
    } else if (kind === "remove") {
      if (!source) return;
      action = { kind, source };
    } else action = { kind };
    setDone(0);
    setError(false);
    const notify = useYomiriStore.getState().setStatusMessage;
    try {
      const { failed, refreshed } = await applyBookAction(
        books.map((b) => b.id),
        action,
        setDone,
      );
      notify(
        !refreshed
          ? tr("Daftar buku belum diperbarui. Muat ulang sebelum mencoba lagi.")
          : failed.size
            ? tr("{0} dari {1} buku gagal diproses.", failed.size, books.length)
            : tr("{0} buku berhasil diperbarui.", books.length),
      );
      close(failed);
    } catch {
      setDone(null);
      setError(true);
    }
  }

  return (
    <dialog
      className="hr-popover hr-book-action"
      ref={dialog}
      aria-labelledby="hr-book-action-title"
      onCancel={(e) => {
        e.preventDefault();
        if (!busy) close();
      }}
    >
      <h2 id="hr-book-action-title" className="text-lg font-semibold">
        {title}
      </h2>
      <p className="mt-2 break-words text-[var(--hr-text-muted)]">
        {countLabel("buku", books.length)} ·{" "}
        {books
          .slice(0, 3)
          .map((b) => b.title)
          .join(", ")}
        {books.length > 3 && "…"}
      </p>
      {kind === "purge" && (
        <p className="mt-3 font-medium text-[var(--hr-red)]">
          {tr(
            "Buku dan data bacanya akan dihapus permanen. Tindakan ini tidak dapat dibatalkan.",
          )}
        </p>
      )}
      {kind === "remove" && (
        <p className="mt-3">{tr("Buku tetap tersedia di pustaka.")}</p>
      )}
      {kind === "shelf" && (
        <fieldset disabled={busy} className="mt-4 min-w-0">
          <label className="block font-medium">
            {tr("Rak tujuan")}
            <select
              className="hr-select mt-2 block h-12 w-full px-3"
              value={destination}
              onChange={(e) => setDestination(e.target.value)}
            >
              {destinations.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.name}
                </option>
              ))}
            </select>
          </label>
          {source && (
            <label className="mt-2 flex min-h-11 items-center gap-2">
              <input
                type="checkbox"
                checked={move}
                onChange={(e) => setMove(e.target.checked)}
              />
              {tr("Keluarkan juga dari rak asal")}
            </label>
          )}
        </fieldset>
      )}
      {error && (
        <p role="alert" className="mt-3">
          {tr(
            "Belum bisa memproses buku. Pastikan perubahan tersimpan dan coba lagi.",
          )}
        </p>
      )}
      {busy ? (
        <p role="status" className="mt-4 tabular-nums">
          {tr("Memproses buku {0} dari {1}…", done, books.length)}
        </p>
      ) : (
        <div className="mt-5 flex flex-wrap justify-end gap-2">
          <button type="button" className="hr-pill-btn" onClick={() => close()}>
            {tr("Batal")}
          </button>
          <button
            type="button"
            className="hr-btn-primary"
            data-danger={kind === "purge"}
            onClick={() => void submit()}
          >
            {kind === "shelf"
              ? move
                ? tr("Pindahkan")
                : tr("Tambahkan")
              : title}
          </button>
        </div>
      )}
    </dialog>
  );
}
