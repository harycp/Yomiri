import { tr, type Message } from "./i18n";
/**
 * Canonical cross-platform Keyboard Shortcut registry, matcher, conflict detector & recorder.
 * Uses normalized strings (`Mod+K`, `ArrowRight`, `Shift+Space`) where `Mod` maps to `Ctrl`
 * on Windows/Linux and `Cmd` on macOS.
 */

export type ShortcutActionId =
  | "command_palette"
  | "toggle_sidebar"
  | "import_book"
  | "open_settings"
  | "lock_app"
  | "reader_search"
  | "reader_bookmark"
  | "reader_read_aloud"
  | "reader_next_page"
  | "reader_prev_page"
  | "reader_exit";

export interface ShortcutActionMeta {
  id: ShortcutActionId;
  label: Message;
  group: "Umum" | "Ruang Baca";
  defaults: string[];
}

export const SHORTCUT_ACTIONS: ShortcutActionMeta[] = [
  {
    id: "command_palette",
    label: "Buka Palet Perintah",
    group: "Umum",
    defaults: ["Mod+K"],
  },
  {
    id: "toggle_sidebar",
    label: "Tampilkan / Sembunyikan Panel Samping",
    group: "Umum",
    defaults: ["Mod+B"],
  },
  {
    id: "import_book",
    label: "Impor Buku Baru",
    group: "Umum",
    defaults: ["Mod+O"],
  },
  {
    id: "open_settings",
    label: "Buka Pengaturan",
    group: "Umum",
    defaults: ["Mod+,"],
  },
  {
    id: "lock_app",
    label: "Kunci Aplikasi Sekarang",
    group: "Umum",
    defaults: ["Mod+Shift+L"],
  },
  {
    id: "reader_search",
    label: "Cari Teks di Dalam Buku",
    group: "Ruang Baca",
    defaults: ["Mod+F"],
  },
  {
    id: "reader_bookmark",
    label: "Tandai / Hapus Penanda Halaman",
    group: "Ruang Baca",
    defaults: ["Mod+D"],
  },
  {
    id: "reader_read_aloud",
    label: "Mulai / Jeda Baca Suara",
    group: "Ruang Baca",
    defaults: ["Mod+Shift+R"],
  },
  {
    id: "reader_next_page",
    label: "Halaman Berikutnya",
    group: "Ruang Baca",
    defaults: ["ArrowRight", "PageDown", "Space"],
  },
  {
    id: "reader_prev_page",
    label: "Halaman Sebelumnya",
    group: "Ruang Baca",
    defaults: ["ArrowLeft", "PageUp", "Shift+Space"],
  },
  {
    id: "reader_exit",
    label: "Tutup Panel / Kembali",
    group: "Ruang Baca",
    defaults: ["Escape"],
  },
];

export function getEffectiveBindings(
  actionId: ShortcutActionId,
  overrides?: Record<string, string[]> | null,
): string[] {
  const custom = overrides?.[actionId];
  if (Array.isArray(custom) && custom.length > 0) {
    return custom;
  }
  return SHORTCUT_ACTIONS.find((a) => a.id === actionId)?.defaults ?? [];
}

function normalizeEventKey(e: KeyboardEvent): string | null {
  const k = e.key;
  if (
    k === "Control" ||
    k === "Meta" ||
    k === "Shift" ||
    k === "Alt" ||
    k === "Dead"
  ) {
    return null;
  }
  if (k === " " || e.code === "Space") return "Space";
  if (k.length === 1) return k.toUpperCase();
  return k;
}

/** Records a `KeyboardEvent` into a canonical binding string like `"Mod+Shift+L"` or `"ArrowRight"`. */
export function recordKeyEvent(e: KeyboardEvent): string | null {
  const mainKey = normalizeEventKey(e);
  if (!mainKey) return null;
  const parts: string[] = [];
  if (e.ctrlKey || e.metaKey) parts.push("Mod");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  parts.push(mainKey);
  return parts.join("+");
}

export function eventMatchesBinding(
  e: KeyboardEvent,
  binding: string,
): boolean {
  const parts = binding.split("+").map((p) => p.trim());
  if (parts.length === 0) return false;
  const keyPart = parts[parts.length - 1];
  const wantMod = parts.includes("Mod");
  const wantAlt = parts.includes("Alt");
  const wantShift = parts.includes("Shift");

  if ((e.ctrlKey || e.metaKey) !== wantMod) return false;
  if (e.altKey !== wantAlt) return false;
  if (e.shiftKey !== wantShift) return false;

  const actualKey = normalizeEventKey(e);
  if (!actualKey) return false;
  return actualKey.toLowerCase() === keyPart.toLowerCase();
}

export function eventMatchesAction(
  e: KeyboardEvent,
  actionId: ShortcutActionId,
  overrides?: Record<string, string[]> | null,
): boolean {
  const bindings = getEffectiveBindings(actionId, overrides);
  return bindings.some((b) => eventMatchesBinding(e, b));
}

export function formatBindingLabel(binding: string): string {
  const isMac =
    typeof navigator !== "undefined" &&
    navigator.platform.toLowerCase().includes("mac");
  return binding
    .split("+")
    .map((p) => {
      if (p === "Mod") return isMac ? "⌘" : "Ctrl";
      if (p === "ArrowRight") return "→";
      if (p === "ArrowLeft") return "←";
      if (p === "ArrowUp") return "↑";
      if (p === "ArrowDown") return "↓";
      if (p === "Space") return tr("Spasi");
      if (p === "Escape") return "Esc";
      return p;
    })
    .join("+");
}

export function findShortcutConflict(
  binding: string,
  excludeActionId: ShortcutActionId,
  overrides?: Record<string, string[]> | null,
): ShortcutActionMeta | null {
  const norm = binding.toLowerCase();
  for (const action of SHORTCUT_ACTIONS) {
    if (action.id === excludeActionId) continue;
    const list = getEffectiveBindings(action.id, overrides);
    if (list.some((b) => b.toLowerCase() === norm)) {
      return action;
    }
  }
  return null;
}
