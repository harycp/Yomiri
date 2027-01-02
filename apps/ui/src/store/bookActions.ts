import {
  assignBookToShelf,
  deleteBook,
  removeBookFromShelf,
  restoreBook,
} from "../lib/tauri";
import { librarySession } from "../lib/librarySession";
import { saveLibraryChanges, useYomiriStore } from "./useYomiriStore";

export type BookAction =
  | { kind: "trash" | "restore" | "purge" }
  | { kind: "shelf"; destination: string; source?: string }
  | { kind: "remove"; source: string };

// Keep the complete operation inside the library replacement barrier. A failed
// assignment must never remove the original shelf membership.
export async function applyBookAction(
  ids: string[],
  action: BookAction,
  progress: (completed: number) => void,
) {
  const state = useYomiriStore.getState;
  if (librarySession.busy() || state().syncing || state().importing)
    throw Error("library_busy");
  return librarySession.command(async () => {
    const trash = action.kind === "purge" || action.kind === "restore";
    if (action.kind === "trash" || action.kind === "purge")
      await saveLibraryChanges();
    const library = state();
    const available = new Set(
      (trash ? library.deletedBooks : library.books).map((b) => b.id),
    );
    const shelves = new Set(library.shelves.map((s) => s.id));
    if (
      !ids.length ||
      ids.some((id) => !available.has(id)) ||
      ("source" in action && action.source && !shelves.has(action.source)) ||
      (action.kind === "shelf" &&
        (!shelves.has(action.destination) ||
          action.source === action.destination))
    )
      throw Error("library_changed");

    const failed = new Set<string>();
    const open = new Set(library.openTabs.map((tab) => tab.bookId));
    let done = 0;
    for (const id of new Set(ids)) {
      try {
        switch (action.kind) {
          case "shelf":
            await assignBookToShelf(action.destination, id);
            if (action.source) await removeBookFromShelf(action.source, id);
            break;
          case "remove":
            await removeBookFromShelf(action.source, id);
            break;
          case "restore":
            await restoreBook(id);
            break;
          case "trash":
          case "purge":
            if (open.has(id)) await library.closeBookTab(id);
            await deleteBook(id, action.kind === "purge");
        }
      } catch {
        failed.add(id);
      }
      progress(++done);
    }
    // Refresh once for the entire batch, including partial successes.
    const refreshed = await library.refreshLibrary().then(
      () => true,
      () => false,
    );
    return { failed, refreshed };
  });
}
