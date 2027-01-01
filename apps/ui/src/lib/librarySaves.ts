/** Every strict save waits for all writers, even if one fails synchronously.
 * Start each writer immediately to capture the reader before DOM teardown. */
export interface LibraryWriter {
  save: () => Promise<unknown>;
  pending?: () => boolean;
  background?: () => Promise<unknown>;
}

export function coordinateSaves(writers: readonly LibraryWriter[]) {
  async function flushBackgroundChanges() {
    await Promise.allSettled(
      writers.map(async (writer) => writer.background?.()),
    );
  }

  async function saveLibraryChanges() {
    const results = await Promise.allSettled(
      writers.map(async (writer) => writer.save()),
    );
    // A new edit may arrive after its own flush while a slower writer drains.
    if (
      results.some((result) => result.status === "rejected") ||
      writers.some((writer) => writer.pending?.())
    ) {
      throw Error("library_pending");
    }
  }
  return { flushBackgroundChanges, saveLibraryChanges };
}
