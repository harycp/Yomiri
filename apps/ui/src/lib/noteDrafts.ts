import { readNoteDraft, writeNoteDraft, type NoteDraft } from "./tauri";

// Keep pending changes across drawer unmounts and serialize writes per note.
const queue = new Map<string, Promise<void>>();
const pending = new Map<
  string,
  {
    value: NoteDraft | null;
    timer: ReturnType<typeof setTimeout>;
    notify: (ok: boolean) => void;
  }
>();

export function scheduleDraft(
  id: string,
  value: NoteDraft | null,
  notify: (ok: boolean) => void,
) {
  clearTimeout(pending.get(id)?.timer);
  const timer = setTimeout(() => void flushDraft(id), 400);
  pending.set(id, { value, timer, notify });
}

export async function flushDraft(id: string) {
  const edit = pending.get(id);
  const previous = queue.get(id);
  if (!edit) return previous;
  pending.delete(id);
  clearTimeout(edit.timer);
  const task = (previous ?? Promise.resolve())
    .then(() => writeNoteDraft(id, edit.value))
    .then(
      () => edit.notify(true),
      () => {
        if (!pending.has(id) && queue.get(id) === task) pending.set(id, edit);
        edit.notify(false);
      },
    )
    .finally(() => {
      if (queue.get(id) === task) queue.delete(id);
    });
  queue.set(id, task);
  return task;
}

export function hasPendingDrafts() {
  return pending.size > 0 || queue.size > 0;
}

export async function flushDrafts(strict = false) {
  await Promise.all(
    [...new Set([...pending.keys(), ...queue.keys()])].map(flushDraft),
  );
  if (strict && hasPendingDrafts()) throw new Error("draft_pending");
}

export async function recoverDraft(id: string) {
  await flushDraft(id);
  return pending.get(id)?.value ?? readNoteDraft(id);
}

export async function clearDraft(id: string) {
  clearTimeout(pending.get(id)?.timer);
  pending.delete(id);
  // Keep deletes in the same queue so a restore cannot overtake them.
  let saved = false;
  scheduleDraft(id, null, (ok) => {
    saved = ok;
  });
  await flushDraft(id);
  if (!saved) throw new Error("draft_pending");
}
