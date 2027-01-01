/** Order writes by destination. While IPC is busy, keep just the newest
 * complete snapshot. Roll back to the last acknowledged snapshot on failure.
 * A reader reopened during a pending write must wait before loading its style.
 */
export function createPreferenceWriter<T>(
  persist: (key: string, value: T) => Promise<unknown>,
) {
  type Job = {
    value: T;
    rollback: (value: T) => void;
    finish: ((ok: boolean) => void)[];
  };
  type Slot = { saved: T; pending?: Job; done: Promise<void> };
  const active = new Map<string, Slot>();
  let failures = 0;
  async function drain(key: string, slot: Slot) {
    while (slot.pending) {
      const job = slot.pending;
      slot.pending = undefined;
      try {
        await persist(key, job.value);
        slot.saved = job.value;
        for (const finish of job.finish) finish(true);
      } catch {
        if (!slot.pending) {
          failures++;
          job.rollback(slot.saved);
        }
        for (const finish of job.finish) finish(false);
      }
    }
    active.delete(key);
  }
  function write(
    key: string,
    previous: T,
    value: T,
    rollback: Job["rollback"],
  ) {
    return new Promise<boolean>((resolve) => {
      const current = active.get(key);
      const superseded = current?.pending;
      const finish = superseded?.finish ?? [];
      finish.push(resolve);
      const job: Job = { value, rollback, finish };
      if (current) {
        current.pending = job;
        return;
      }
      const slot: Slot = {
        saved: previous,
        pending: job,
        done: Promise.resolve(),
      };
      active.set(key, slot);
      slot.done = drain(key, slot);
    });
  }
  async function flush(key: string) {
    while (active.has(key)) await active.get(key)?.done;
  }
  async function flushAll() {
    const start = failures;
    while (active.size)
      await Promise.all([...active.values()].map((slot) => slot.done));
    if (failures !== start) throw Error("preferences_pending");
  }
  return { write, flush, flushAll, hasPending: () => active.size > 0 };
}
