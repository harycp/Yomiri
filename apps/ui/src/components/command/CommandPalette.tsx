import { useEffect, useMemo, useState } from "react";
import {
  BarChart3,
  BookMarked,
  BookOpen,
  HardDrive,
  Coffee,
  FilePlus2,
  Globe,
  Highlighter,
  Lock,
  Moon,
  Package,
  RefreshCw,
  Search,
  Settings,
  Sun,
} from "lucide-react";
import {
  eventMatchesAction,
  formatBindingLabel,
  getEffectiveBindings,
} from "../../lib/shortcuts";
import { pickAndImportHdz } from "../../lib/tauri";
import { useYomiriStore } from "../../store/useYomiriStore";

interface CommandItem {
  id: string;
  label: string;
  category: string;
  shortcut?: string;
  icon: React.ReactNode;
  run: () => void;
}

interface CommandPaletteProps {
  onRequestImportHdz?: () => void;
  onLockNow?: () => void;
  lockEnabled?: boolean;
}

export function CommandPalette({
  onRequestImportHdz,
  onLockNow,
  lockEnabled = false,
}: CommandPaletteProps) {
  const commandPaletteOpen = useYomiriStore((s) => s.commandPaletteOpen);
  const books = useYomiriStore((s) => s.books);
  const shortcuts = useYomiriStore((s) => s.settings.shortcuts);
  const setCommandPaletteOpen = useYomiriStore((s) => s.setCommandPaletteOpen);
  const setActiveNav = useYomiriStore((s) => s.setActiveNav);
  const setTheme = useYomiriStore((s) => s.setTheme);
  const toggleSidebar = useYomiriStore((s) => s.toggleSidebar);
  const importViaDialog = useYomiriStore((s) => s.importViaDialog);
  const openBookInTab = useYomiriStore((s) => s.openBookInTab);
  const refreshLibrary = useYomiriStore((s) => s.refreshLibrary);
  const setStatusMessage = useYomiriStore((s) => s.setStatusMessage);
  const runSyncNow = useYomiriStore((s) => s.runSyncNow);

  const [filter, setFilter] = useState("");
  const [selectedIdx, setSelectedIdx] = useState(0);

  const commands = useMemo<CommandItem[]>(() => {
    const base: CommandItem[] = [
      {
        id: "import-books",
        label: "Impor buku baru",
        category: "Pustaka",
        shortcut: formatBindingLabel(
          getEffectiveBindings("import_book", shortcuts)[0] ?? "Mod+O",
        ),
        icon: <FilePlus2 className="h-4 w-4" />,
        run: () => void importViaDialog(),
      },
      {
        id: "open-vocab",
        label: "Buka Kosakata",
        category: "Pustaka",
        icon: <BookMarked className="h-4 w-4" />,
        run: () => setActiveNav("vocab"),
      },
      {
        id: "open-catalog",
        label: "Buka Katalog Buku",
        category: "Pustaka",
        icon: <Globe className="h-4 w-4" />,
        run: () => setActiveNav("catalog"),
      },
      ...(lockEnabled && onLockNow
        ? [
            {
              id: "lock-app",
              label: "Kunci Aplikasi Sekarang",
              category: "Keamanan",
              shortcut: formatBindingLabel(
                getEffectiveBindings("lock_app", shortcuts)[0] ?? "Mod+Shift+L",
              ),
              icon: <Lock className="h-4 w-4" />,
              run: () => onLockNow(),
            },
          ]
        : []),
      {
        id: "import-hdz",
        label: "Impor paket buku .hdz",
        category: "Pustaka",
        icon: <Package className="h-4 w-4" />,
        run: () => {
          if (onRequestImportHdz) {
            onRequestImportHdz();
            return;
          }
          void pickAndImportHdz().then((rep) => {
            if (rep) {
              void refreshLibrary();
              setStatusMessage(
                `Paket .hdz diimpor (${rep.imported_notes} catatan, ${rep.imported_bookmarks} bookmark, ${rep.imported_vocab} kosakata).`,
              );
            }
          });
        },
      },
      {
        id: "sync-now",
        label: "Sinkronkan pustaka sekarang",
        category: "Penyimpanan",
        icon: <RefreshCw className="h-4 w-4" />,
        run: () => void runSyncNow(),
      },
      {
        id: "nav-books",
        label: "Buka perpustakaan buku",
        category: "Navigasi",
        icon: <BookOpen className="h-4 w-4" />,
        run: () => setActiveNav("all"),
      },
      {
        id: "nav-notes",
        label: "Buka catatan & sorotan",
        category: "Navigasi",
        icon: <Highlighter className="h-4 w-4" />,
        run: () => setActiveNav("notes"),
      },
      {
        id: "nav-stats",
        label: "Buka statistik membaca",
        category: "Navigasi",
        icon: <BarChart3 className="h-4 w-4" />,
        run: () => setActiveNav("stats"),
      },
      {
        id: "nav-sync",
        label: "Buka penyimpanan & cadangan",
        category: "Navigasi",
        icon: <HardDrive className="h-4 w-4" />,
        run: () => setActiveNav("sync"),
      },
      {
        id: "nav-settings",
        label: "Buka pengaturan",
        category: "Navigasi",
        shortcut: "Ctrl+,",
        icon: <Settings className="h-4 w-4" />,
        run: () => setActiveNav("settings"),
      },
      {
        id: "theme-dark",
        label: "Tema: Obsidian Dark",
        category: "Tampilan",
        icon: <Moon className="h-4 w-4" />,
        run: () => setTheme("obsidian_dark"),
      },
      {
        id: "theme-light",
        label: "Tema: Paper Light",
        category: "Tampilan",
        icon: <Sun className="h-4 w-4" />,
        run: () => setTheme("paper_light"),
      },
      {
        id: "theme-sepia",
        label: "Tema: Warm Sepia",
        category: "Tampilan",
        icon: <Coffee className="h-4 w-4" />,
        run: () => setTheme("warm_sepia"),
      },
      {
        id: "toggle-sidebar",
        label: "Tampilkan / sembunyikan sidebar",
        category: "Tampilan",
        shortcut: "Ctrl+B",
        icon: <BookOpen className="h-4 w-4" />,
        run: () => toggleSidebar(),
      },
    ];

    const bookCommands: CommandItem[] = books.slice(0, 30).map((b) => ({
      id: `open-book-${b.id}`,
      label: `Baca: ${b.title}${b.author ? ` — ${b.author}` : ""}`,
      category: b.format.toUpperCase(),
      icon: <BookOpen className="h-4 w-4" />,
      run: () => void openBookInTab(b.id),
    }));

    return [...base, ...bookCommands];
  }, [
    books,
    importViaDialog,
    onRequestImportHdz,
    openBookInTab,
    runSyncNow,
    setActiveNav,
    refreshLibrary,
    setStatusMessage,
    setTheme,
    toggleSidebar,
  ]);

  const filtered = useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return commands;
    return commands.filter(
      (c) =>
        c.label.toLowerCase().includes(q) ||
        c.category.toLowerCase().includes(q),
    );
  }, [commands, filter]);

  useEffect(() => {
    setSelectedIdx(0);
  }, [filter, commandPaletteOpen]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (eventMatchesAction(e, "command_palette", shortcuts)) {
        e.preventDefault();
        setCommandPaletteOpen(!commandPaletteOpen);
        return;
      }
      if (eventMatchesAction(e, "toggle_sidebar", shortcuts)) {
        e.preventDefault();
        toggleSidebar();
        return;
      }
      if (eventMatchesAction(e, "import_book", shortcuts)) {
        e.preventDefault();
        void importViaDialog();
        return;
      }
      if (eventMatchesAction(e, "open_settings", shortcuts)) {
        e.preventDefault();
        setActiveNav("settings");
        return;
      }
      if (
        lockEnabled &&
        onLockNow &&
        eventMatchesAction(e, "lock_app", shortcuts)
      ) {
        e.preventDefault();
        onLockNow();
        return;
      }
      if (!commandPaletteOpen) return;

      if (e.key === "Escape") {
        setCommandPaletteOpen(false);
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        setSelectedIdx((i) =>
          Math.min(i + 1, Math.max(filtered.length - 1, 0)),
        );
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        setSelectedIdx((i) => Math.max(i - 1, 0));
      } else if (e.key === "Enter" && filtered[selectedIdx]) {
        e.preventDefault();
        filtered[selectedIdx].run();
        setCommandPaletteOpen(false);
        setFilter("");
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    commandPaletteOpen,
    filtered,
    importViaDialog,
    lockEnabled,
    onLockNow,
    selectedIdx,
    setActiveNav,
    setCommandPaletteOpen,
    shortcuts,
    toggleSidebar,
  ]);

  if (!commandPaletteOpen) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center pt-20"
      style={{ backgroundColor: "rgba(0, 0, 0, 0.5)" }}
      onClick={() => setCommandPaletteOpen(false)}
    >
      <div
        className="hr-popover w-full max-w-lg overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div
          className="flex items-center gap-3 border-b px-4 py-3.5"
          style={{ borderColor: "var(--hr-border-subtle)" }}
        >
          <Search
            className="h-4 w-4 shrink-0"
            style={{ color: "var(--hr-text-faint)" }}
          />
          <input
            autoFocus
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            placeholder="Cari perintah, buku, atau tema…"
            className="w-full bg-transparent text-[14px] outline-none placeholder:text-[var(--hr-text-faint)]"
            style={{ color: "var(--hr-text)" }}
          />
          <kbd
            className="rounded-md px-2 py-0.5 text-[11px]"
            style={{
              backgroundColor: "var(--hr-surface)",
              color: "var(--hr-text-muted)",
            }}
          >
            Esc
          </kbd>
        </div>

        <div className="max-h-80 overflow-y-auto p-2">
          {filtered.length === 0 ? (
            <div
              className="px-3 py-8 text-center text-[13px]"
              style={{ color: "var(--hr-text-muted)" }}
            >
              Tidak ada perintah atau buku yang cocok.
            </div>
          ) : (
            filtered.map((item, idx) => {
              const active = idx === selectedIdx;
              return (
                <button
                  key={item.id}
                  type="button"
                  onMouseEnter={() => setSelectedIdx(idx)}
                  onClick={() => {
                    item.run();
                    setCommandPaletteOpen(false);
                    setFilter("");
                  }}
                  className="flex w-full items-center justify-between gap-3 rounded-xl px-3 py-2.5 text-left text-[13px] transition-colors"
                  style={{
                    backgroundColor: active
                      ? "var(--hr-selected)"
                      : "transparent",
                    color: active ? "var(--hr-text)" : "var(--hr-text-muted)",
                    fontWeight: active ? 500 : 400,
                  }}
                >
                  <span className="flex min-w-0 items-center gap-2.5">
                    <span className="shrink-0 opacity-75">{item.icon}</span>
                    <span className="truncate">{item.label}</span>
                  </span>
                  <span className="flex shrink-0 items-center gap-2">
                    <span
                      className="text-[11px]"
                      style={{ color: "var(--hr-text-faint)" }}
                    >
                      {item.category}
                    </span>
                    {item.shortcut && (
                      <kbd
                        className="rounded-md px-1.5 py-0.5 text-[10px]"
                        style={{
                          backgroundColor: "var(--hr-surface)",
                          color: "var(--hr-text-muted)",
                        }}
                      >
                        {item.shortcut}
                      </kbd>
                    )}
                  </span>
                </button>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}
