import type { Note } from "./tauri";

// The tracker is the only clock. Hold a baseline across pauses and tab switches.
export interface FocusRun {
  target: number;
  hidden: boolean;
  elapsed: number;
  baseline: number;
  pages: number;
  notes: string[];
  highlights: string[];
}

export function focusSeconds(run: FocusRun, active: number) {
  const seconds = run.elapsed + Math.max(0, active - run.baseline);
  return run.target ? Math.min(run.target, seconds) : seconds;
}

export function focusMarks(notes: Note[]) {
  const visible = notes.filter(
    (n) => !n.deleted_at && n.content_format !== "ink_svg",
  );
  return {
    notes: visible.filter((n) => n.note_content.trim()).map((n) => n.id),
    highlights: visible.filter((n) => n.quote_text.trim()).map((n) => n.id),
  };
}

export function summarizeFocus(run: FocusRun, active: number, notes: Note[]) {
  const now = focusMarks(notes);
  const seconds = focusSeconds(run, active);
  const added = (ids: string[], before: string[]) => {
    const old = new Set(before);
    return ids.filter((id) => !old.has(id)).length;
  };
  return {
    seconds,
    completed: run.target > 0 && seconds >= run.target,
    pages: run.pages,
    notes: added(now.notes, run.notes),
    highlights: added(now.highlights, run.highlights),
  };
}
