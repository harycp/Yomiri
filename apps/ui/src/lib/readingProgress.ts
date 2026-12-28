import type { ReadingProgress } from "./tauri";

type Snapshot = () => ReadingProgress;

// Measure after scrolling settles, or synchronously before the old DOM detaches.
// Serialize writes per book so a slower save cannot replace a newer position.
export function createProgressWriter(
  write: (progress: ReadingProgress) => Promise<void>,
  onError: () => void,
) {
  const pending = new Map<
    string,
    { snapshot: Snapshot; timer: ReturnType<typeof setTimeout> }
  >();
  const writes = new Map<string, Promise<void>>();
  const failed = new Map<string, ReadingProgress>();

  function flush(bookId: string): Promise<void> {
    const next = pending.get(bookId);
    const previous = writes.get(bookId);
    if (!next) return previous ?? Promise.resolve();
    clearTimeout(next.timer);
    pending.delete(bookId);
    const progress = next.snapshot();
    const save = () =>
      write(progress).then(() => {
        failed.delete(bookId);
      });
    const result = (previous ? previous.then(save) : save())
      .catch(() => {
        failed.set(bookId, progress);
        onError();
      })
      .finally(() => {
        if (writes.get(bookId) === result) writes.delete(bookId);
      });
    writes.set(bookId, result);
    return result;
  }

  function schedule(bookId: string, snapshot: Snapshot) {
    clearTimeout(pending.get(bookId)?.timer);
    const timer = setTimeout(() => void flush(bookId), 380);
    pending.set(bookId, { snapshot, timer });
  }

  async function flushAll() {
    const books = new Set([...pending.keys(), ...writes.keys()]);
    await Promise.all([...books].map(flush));
  }

  async function beforeUpdate() {
    await flushAll();
    for (const [id, row] of failed) {
      await write(row);
      if (failed.get(id) === row) failed.delete(id);
    }
  }

  return { schedule, flush, flushAll, beforeUpdate };
}
