import type { Book, ReadingProgress } from "./tauri";

// Rank actual saved positions, without promoting a book just opened for a peek.
// Keep only three candidates, even for a very large library.
export function recentUnfinished(
  books: Book[],
  progress: Record<string, ReadingProgress>,
) {
  const result: { book: Book; position: ReadingProgress; time: number }[] = [];
  for (const book of books) {
    const position = progress[book.id];
    if (
      book.deleted_at ||
      !position ||
      position.cycle?.finished_at ||
      !(
        position.percentage > 0 ||
        position.page > 1 ||
        position.chapter_index > 0
      )
    )
      continue;
    const time = Date.parse(position.updated_at);
    if (!Number.isFinite(time)) continue;
    const i = result.findIndex((entry) => entry.time < time);
    if (i < 0 && result.length === 3) continue;
    result.splice(i < 0 ? result.length : i, 0, { book, position, time });
    if (result.length > 3) result.pop();
  }
  return result;
}
