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

  // Both first attempts and retries belong to the same FIFO. Publish the tail
  // before calling the store, whose optimistic update can notify subscribers.
  function enqueue(bookId: string, progress: ReadingProgress) {
    const previous = writes.get(bookId) ?? Promise.resolve();
    failed.delete(bookId);
    const result = previous
      .then(() => write(progress))
      .catch(() => {
        if (writes.get(bookId) === result) {
          failed.set(bookId, progress);
          onError();
        }
      })
      .finally(() => {
        if (writes.get(bookId) === result) writes.delete(bookId);
      });
    writes.set(bookId, result);
    return result;
  }

  function flush(bookId: string): Promise<void> {
    const next = pending.get(bookId);
    if (!next) return writes.get(bookId) ?? Promise.resolve();
    clearTimeout(next.timer);
    pending.delete(bookId);
    return enqueue(bookId, next.snapshot());
  }

  function schedule(bookId: string, snapshot: Snapshot) {
    clearTimeout(pending.get(bookId)?.timer);
    const timer = setTimeout(() => void flush(bookId), 380);
    pending.set(bookId, { snapshot, timer });
  }

  async function flushAll() {
    while (pending.size || writes.size) {
      for (const id of pending.keys()) void flush(id);
      await Promise.all([...writes.values()]);
    }
  }

  async function beforeUpdate() {
    // One retry per failed snapshot per barrier. New edits can arrive during
    // any await, including a deliberate move backwards.
    const retried = new Set<ReadingProgress>();
    for (;;) {
      await flushAll();
      if (pending.size || writes.size) continue;
      if (!failed.size) return;
      for (const [id, row] of failed) {
        if (retried.has(row)) continue;
        retried.add(row);
        void enqueue(id, row);
      }
      if (!writes.size) throw new Error("progress_pending");
    }
  }

  const hasPending = () =>
    pending.size > 0 || writes.size > 0 || failed.size > 0;
  return { schedule, flush, flushAll, beforeUpdate, hasPending };
}
