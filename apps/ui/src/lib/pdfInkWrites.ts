import type { InkObject, PdfInkPage } from "./tauri";

// A page can unmount and remount while SQLite is still writing. Retain the
// latest complete state (including an explicit clear) until acknowledged.
export function createInkWriter(
  save: (page: PdfInkPage) => Promise<unknown>,
  error: () => void,
) {
  type Slot = {
    latest: PdfInkPage;
    timer?: ReturnType<typeof setTimeout>;
    running?: Promise<void>;
  };
  const slots = new Map<string, Slot>();
  const key = (book: string, index: number) => JSON.stringify([book, index]);

  function drain(id: string, slot: Slot): Promise<void> {
    clearTimeout(slot.timer);
    if (slot.running) return slot.running;
    slot.running = Promise.resolve().then(async () => {
      for (;;) {
        const page = slot.latest;
        try {
          await save(page);
        } catch {
          if (slot.latest !== page) continue;
          slot.running = undefined;
          error();
          return;
        }
        if (slot.latest === page) {
          slots.delete(id);
          return;
        }
      }
    });
    return slot.running;
  }

  function schedule(book: string, index: number, items: InkObject[]) {
    const id = key(book, index);
    const latest = {
      book_id: book,
      page_index: index,
      items,
      updated_at: new Date().toISOString(),
    };
    const slot: Slot = slots.get(id) ?? { latest };
    slot.latest = latest;
    slots.set(id, slot);
    clearTimeout(slot.timer);
    if (slot.running) return;
    if (!items.length) void drain(id, slot);
    else slot.timer = setTimeout(() => void drain(id, slot), 280);
  }

  async function flush(book: string, index: number) {
    const id = key(book, index);
    const slot = slots.get(id);
    if (slot) await drain(id, slot);
    return slots.get(id)?.latest;
  }

  const editors = new Set<() => void>();
  function onFlush(commit: () => void) {
    editors.add(commit);
    return () => {
      editors.delete(commit);
    };
  }

  async function flushAll(strict = false) {
    for (const commit of editors) commit();
    await Promise.all(Array.from(slots, ([id, slot]) => drain(id, slot)));
    if (strict && slots.size) throw new Error("ink_pending");
  }
  return {
    schedule,
    flush,
    flushAll,
    onFlush,
    hasPending: () => slots.size > 0,
  };
}
