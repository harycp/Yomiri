import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  AlertTriangle,
  ArrowUpDown,
  BarChart3,
  BookMarked,
  Check,
  ChevronDown,
  Clock,
  Cloud,
  Coffee,
  Command,
  FilePlus2,
  Globe,
  Heart,
  Highlighter,
  LayoutGrid,
  LayoutList,
  Library,
  List,
  Lock,
  Menu,
  Moon,
  Package,
  PanelLeft,
  Plus,
  RefreshCw,
  Search,
  Settings,
  Sun,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { BrandMark } from "./components/brand/BrandMark";
import { SplashIntro } from "./components/brand/SplashIntro";
import { CloudSyncWorkspace } from "./components/cloud/CloudSyncWorkspace";
import { CommandPalette } from "./components/command/CommandPalette";
import { BookCard } from "./components/library/BookCard";
import { BookMetadataModal } from "./components/library/BookMetadataModal";
import { NotesWorkspace } from "./components/library/NotesWorkspace";
import { OpdsCatalogWorkspace } from "./components/library/OpdsCatalogWorkspace";
import { SendToKindleModal } from "./components/library/SendToKindleModal";
import { SettingsPanel } from "./components/library/SettingsPanel";
import { StatsDashboard } from "./components/library/StatsDashboard";
import { VocabWorkspace } from "./components/library/VocabWorkspace";
import { ReaderWorkspace } from "./components/reader/ReaderWorkspace";
import { AppLockOverlay } from "./components/security/AppLockOverlay";
import { generateMissingPdfCover } from "./lib/pdfCoverGenerator";
import { useIsMobile } from "./lib/useIsMobile";
import {
  type AppLockStatus,
  type HdzInspectReport,
  buildHareadUrl,
  checkAppUpdates,
  getAppLockStatus,
  importBookHdzPath,
  inspectBookHdzPath,
  isTauriRuntime,
  onAuthUpdated,
  onSyncUpdated,
  pickAndInspectHdz,
} from "./lib/tauri";
import {
  type LibrarySort,
  type LibraryStatusFilter,
  type NavSection,
  useHareadStore,
} from "./store/useHareadStore";

const SUPPORTED_DROP_EXTENSIONS = new Set([
  "epub",
  "pdf",
  "mobi",
  "prc",
  "azw",
  "azw3",
  "kf8",
  "docx",
  "doc",
  "rtf",
  "umd",
  "chm",
  "xps",
  "oxps",
  "djvu",
  "djv",
  "ofd",
  "pptx",
  "ppt",
  "cbz",
  "cbr",
  "cbt",
  "cb7",
  "txt",
  "md",
  "markdown",
  "html",
  "htm",
  "xhtml",
  "mhtml",
  "mht",
  "fb2",
  "hdz",
]);

function filterSupportedDropPaths(paths: string[]): string[] {
  return paths.filter((p) => {
    const ext = p.split(".").pop()?.toLowerCase() ?? "";
    return SUPPORTED_DROP_EXTENSIONS.has(ext);
  });
}

const MAIN_NAV: { id: NavSection; label: string; icon: React.ReactNode }[] = [
  { id: "all", label: "Buku", icon: <Library className="h-[18px] w-[18px]" /> },
  {
    id: "recent",
    label: "Terakhir Dibaca",
    icon: <Clock className="h-[18px] w-[18px]" />,
  },
  {
    id: "favorites",
    label: "Favorit",
    icon: <Heart className="h-[18px] w-[18px]" />,
  },
  {
    id: "notes",
    label: "Catatan & Sorotan",
    icon: <Highlighter className="h-[18px] w-[18px]" />,
  },
  {
    id: "vocab",
    label: "Kosakata",
    icon: <BookMarked className="h-[18px] w-[18px]" />,
  },
  {
    id: "catalog",
    label: "Katalog Buku",
    icon: <Globe className="h-[18px] w-[18px]" />,
  },
  {
    id: "trash",
    label: "Sampah",
    icon: <Trash2 className="h-[18px] w-[18px]" />,
  },
];

const FOOTER_NAV: { id: NavSection; label: string; icon: React.ReactNode }[] = [
  {
    id: "stats",
    label: "Statistik Baca",
    icon: <BarChart3 className="h-[18px] w-[18px]" />,
  },
  {
    id: "sync",
    label: "Sinkronisasi",
    icon: <Cloud className="h-[18px] w-[18px]" />,
  },
  {
    id: "settings",
    label: "Pengaturan",
    icon: <Settings className="h-[18px] w-[18px]" />,
  },
];

const SORT_OPTIONS: { id: LibrarySort; label: string }[] = [
  { id: "added", label: "Terakhir Ditambahkan" },
  { id: "opened", label: "Terakhir Dibuka" },
  { id: "title", label: "Judul A–Z" },
  { id: "author", label: "Penulis A–Z" },
  { id: "progress", label: "Progres Baca" },
];

const STATUS_OPTIONS: { id: LibraryStatusFilter; label: string }[] = [
  { id: "all", label: "Semua" },
  { id: "unread", label: "Belum dibaca" },
  { id: "reading", label: "Sedang dibaca" },
  { id: "finished", label: "Selesai" },
];

function useOutsideClose(
  ref: React.RefObject<HTMLElement | null>,
  open: boolean,
  onClose: () => void,
) {
  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [ref, open, onClose]);
}

export function App() {
  const theme = useHareadStore((s) => s.theme);
  const settings = useHareadStore((s) => s.settings);
  const customFonts = useHareadStore((s) => s.customFonts);
  const activeNav = useHareadStore((s) => s.activeNav);
  const activeShelfId = useHareadStore((s) => s.activeShelfId);
  const sidebarOpen = useHareadStore((s) => s.sidebarOpen);
  const viewMode = useHareadStore((s) => s.viewMode);
  const coverSize = useHareadStore((s) => s.coverSize);
  const sortBy = useHareadStore((s) => s.sortBy);
  const statusFilter = useHareadStore((s) => s.statusFilter);
  const searchQuery = useHareadStore((s) => s.searchQuery);
  const appInfo = useHareadStore((s) => s.appInfo);
  const books = useHareadStore((s) => s.books);
  const deletedBooks = useHareadStore((s) => s.deletedBooks);
  const shelfBooks = useHareadStore((s) => s.shelfBooks);
  const shelves = useHareadStore((s) => s.shelves);
  const progressByBookId = useHareadStore((s) => s.progressByBookId);
  const openTabs = useHareadStore((s) => s.openTabs);
  const activeTabId = useHareadStore((s) => s.activeTabId);
  const importing = useHareadStore((s) => s.importing);
  const statusMessage = useHareadStore((s) => s.statusMessage);
  const syncConfigView = useHareadStore((s) => s.syncConfigView);
  const syncing = useHareadStore((s) => s.syncing);
  const metadataModalBook = useHareadStore((s) => s.metadataModalBook);
  const kindleModalBook = useHareadStore((s) => s.kindleModalBook);

  const bootstrap = useHareadStore((s) => s.bootstrap);
  const cycleTheme = useHareadStore((s) => s.cycleTheme);
  const setTheme = useHareadStore((s) => s.setTheme);
  const updateSettings = useHareadStore((s) => s.updateSettings);
  const addGlobalNoteTag = useHareadStore((s) => s.addGlobalNoteTag);
  const refreshCustomFonts = useHareadStore((s) => s.refreshCustomFonts);
  const refreshLibrary = useHareadStore((s) => s.refreshLibrary);
  const setActiveNav = useHareadStore((s) => s.setActiveNav);
  const selectShelf = useHareadStore((s) => s.selectShelf);
  const toggleSidebar = useHareadStore((s) => s.toggleSidebar);
  const setViewMode = useHareadStore((s) => s.setViewMode);
  const setCoverSize = useHareadStore((s) => s.setCoverSize);
  const setSortBy = useHareadStore((s) => s.setSortBy);
  const setStatusFilter = useHareadStore((s) => s.setStatusFilter);
  const setCommandPaletteOpen = useHareadStore((s) => s.setCommandPaletteOpen);
  const setSearchQuery = useHareadStore((s) => s.setSearchQuery);
  const setActiveTab = useHareadStore((s) => s.setActiveTab);
  const setStatusMessage = useHareadStore((s) => s.setStatusMessage);
  const setAuthStatus = useHareadStore((s) => s.setAuthStatus);
  const handleSyncEvent = useHareadStore((s) => s.handleSyncEvent);
  const runSyncNow = useHareadStore((s) => s.runSyncNow);
  const setMetadataModalBook = useHareadStore((s) => s.setMetadataModalBook);
  const setKindleModalBook = useHareadStore((s) => s.setKindleModalBook);
  const applyUpdatedBook = useHareadStore((s) => s.applyUpdatedBook);
  const importViaDialog = useHareadStore((s) => s.importViaDialog);
  const importPaths = useHareadStore((s) => s.importPaths);
  const openBookInTab = useHareadStore((s) => s.openBookInTab);
  const openBookAtLocation = useHareadStore((s) => s.openBookAtLocation);
  const closeBookTab = useHareadStore((s) => s.closeBookTab);
  const toggleFavorite = useHareadStore((s) => s.toggleFavorite);
  const togglePinned = useHareadStore((s) => s.togglePinned);
  const setBookReadStatus = useHareadStore((s) => s.setBookReadStatus);
  const exportHdzPackage = useHareadStore((s) => s.exportHdzPackage);
  const moveToTrash = useHareadStore((s) => s.moveToTrash);
  const restoreFromTrash = useHareadStore((s) => s.restoreFromTrash);
  const deletePermanently = useHareadStore((s) => s.deletePermanently);
  const addShelf = useHareadStore((s) => s.addShelf);
  const removeShelf = useHareadStore((s) => s.removeShelf);
  const addBookToShelf = useHareadStore((s) => s.addBookToShelf);

  const [creatingShelf, setCreatingShelf] = useState(false);
  const [shelvesOpen, setShelvesOpen] = useState(true);
  const [sortOpen, setSortOpen] = useState(false);
  const [importMenuOpen, setImportMenuOpen] = useState(false);
  const [mobileDrawerOpen, setMobileDrawerOpen] = useState(false);
  const [mobileSearchOpen, setMobileSearchOpen] = useState(false);
  const isMobile = useIsMobile();
  const sortRef = useRef<HTMLDivElement | null>(null);
  const importRef = useRef<HTMLDivElement | null>(null);
  const closeSort = useCallback(() => setSortOpen(false), []);
  const closeImport = useCallback(() => setImportMenuOpen(false), []);
  useOutsideClose(sortRef, sortOpen, closeSort);
  useOutsideClose(importRef, importMenuOpen, closeImport);
  const coverAttemptedRef = useRef<Set<string>>(new Set());
  const [newShelfName, setNewShelfName] = useState("");
  const [isDraggingFiles, setIsDraggingFiles] = useState(false);
  const [pendingHdzConflicts, setPendingHdzConflicts] = useState<
    HdzInspectReport[]
  >([]);
  const [resolvingHdz, setResolvingHdz] = useState(false);

  const activeHdzConflict = pendingHdzConflicts[0] ?? null;

  const inspectAndImportHdzList = useCallback(
    async (paths: string[]) => {
      for (const path of paths) {
        try {
          const report = await inspectBookHdzPath(path);
          if (report.existing_book_id) {
            setPendingHdzConflicts((prev) => [...prev, report]);
          } else {
            const rep = await importBookHdzPath(report.source_path, "merge");
            await refreshLibrary();
            setStatusMessage(
              `Paket .hdz "${report.book_title}" diimpor (${rep.imported_notes} catatan, ${rep.imported_bookmarks} bookmark, ${rep.imported_vocab} kosakata).`,
            );
          }
        } catch (err) {
          setStatusMessage(`Gagal memeriksa paket .hdz: ${String(err)}`);
        }
      }
    },
    [refreshLibrary, setStatusMessage],
  );

  const handlePickAndImportHdz = useCallback(async () => {
    try {
      const report = await pickAndInspectHdz();
      if (!report) return;
      if (report.existing_book_id) {
        setPendingHdzConflicts((prev) => [...prev, report]);
        return;
      }
      const rep = await importBookHdzPath(report.source_path, "merge");
      await refreshLibrary();
      setStatusMessage(
        `Paket .hdz "${report.book_title}" diimpor (${rep.imported_notes} catatan, ${rep.imported_bookmarks} bookmark, ${rep.imported_vocab} kosakata).`,
      );
    } catch (err) {
      setStatusMessage(`Gagal mengimpor paket .hdz: ${String(err)}`);
    }
  }, [refreshLibrary, setStatusMessage]);

  const handleResolveHdzConflict = useCallback(
    async (policy: "merge" | "skip") => {
      const current = pendingHdzConflicts[0];
      if (!current || resolvingHdz) return;
      setResolvingHdz(true);
      try {
        const rep = await importBookHdzPath(current.source_path, policy);
        await refreshLibrary();
        if (rep.skipped_book) {
          setStatusMessage(
            `Impor paket .hdz "${current.book_title}" dilewati (duplikat MD5).`,
          );
        } else {
          setStatusMessage(
            `Paket .hdz digabungkan: +${rep.imported_notes} catatan, +${rep.imported_bookmarks} bookmark, +${rep.imported_vocab} kosakata (${rep.skipped_duplicates} duplikat dilewati).`,
          );
        }
      } catch (err) {
        setStatusMessage(`Gagal mengimpor paket .hdz: ${String(err)}`);
      } finally {
        setPendingHdzConflicts((prev) => prev.slice(1));
        setResolvingHdz(false);
      }
    },
    [pendingHdzConflicts, refreshLibrary, resolvingHdz, setStatusMessage],
  );

  const [appBootReady, setAppBootReady] = useState(false);
  const [showSplash, setShowSplash] = useState(true);

  // Phase 5: App Lock state (startup lock + inactivity auto-lock) & quiet update check
  const [appLockStatus, setAppLockStatus] = useState<AppLockStatus | null>(
    null,
  );
  const [appLocked, setAppLocked] = useState(false);
  const lastActivityRef = useRef<number>(Date.now());
  const updateCheckedRef = useRef(false);

  useEffect(() => {
    let active = true;
    void Promise.allSettled([
      bootstrap(),
      getAppLockStatus().then((st) => {
        if (!active) return;
        setAppLockStatus(st);
        if (st.enabled && st.has_secret && st.lock_on_startup) {
          setAppLocked(true);
        }
      }),
    ]).finally(() => {
      if (active) setAppBootReady(true);
    });
    return () => {
      active = false;
    };
  }, [bootstrap]);

  useEffect(() => {
    if (
      !appLockStatus?.enabled ||
      !appLockStatus.has_secret ||
      appLockStatus.idle_timeout_minutes <= 0 ||
      appLocked
    ) {
      return;
    }
    const touch = () => {
      lastActivityRef.current = Date.now();
    };
    const events = ["mousemove", "keydown", "mousedown", "wheel"] as const;
    events.forEach((ev) => window.addEventListener(ev, touch, { passive: true }));
    const timer = window.setInterval(() => {
      const idleMs = Date.now() - lastActivityRef.current;
      if (idleMs >= appLockStatus.idle_timeout_minutes * 60_000) {
        setAppLocked(true);
      }
    }, 15_000);
    return () => {
      events.forEach((ev) => window.removeEventListener(ev, touch));
      window.clearInterval(timer);
    };
  }, [appLockStatus, appLocked]);

  useEffect(() => {
    if (
      updateCheckedRef.current ||
      !isTauriRuntime() ||
      settings.auto_check_updates === false
    ) {
      return;
    }
    updateCheckedRef.current = true;
    const t = window.setTimeout(() => {
      void checkAppUpdates(settings.update_channel === "prerelease")
        .then((res) => {
          if (
            res.has_update &&
            res.latest_version !== settings.skipped_update_version
          ) {
            setStatusMessage(
              `Versi baru haread ${res.latest_version} tersedia. Buka Pengaturan → Pembaruan Aplikasi untuk mengunduh.`,
            );
          }
        })
        .catch(() => undefined);
    }, 4500);
    return () => window.clearTimeout(t);
  }, [
    setStatusMessage,
    settings.auto_check_updates,
    settings.skipped_update_version,
    settings.update_channel,
  ]);

  // Listen for background sync & deep-link auth events emitted by the desktop host
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let unlistenSync: (() => void) | null = null;
    let unlistenAuth: (() => void) | null = null;

    void onSyncUpdated((payload) => {
      if (!disposed) void handleSyncEvent(payload);
    }).then((fn) => {
      if (disposed) fn();
      else unlistenSync = fn;
    });

    void onAuthUpdated((status) => {
      if (!disposed) {
        setAuthStatus(status);
        setStatusMessage("Sesi akun haread Cloud berhasil diperbarui.");
      }
    }).then((fn) => {
      if (disposed) fn();
      else unlistenAuth = fn;
    });

    return () => {
      disposed = true;
      unlistenSync?.();
      unlistenAuth?.();
    };
  }, [handleSyncEvent, setAuthStatus, setStatusMessage]);

  // Native OS Drag-and-Drop file import via Tauri v2 Webview events
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let unlisten: (() => void) | null = null;

    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (disposed) return;
        const payload = event.payload;
        if (payload.type === "enter" || payload.type === "over") {
          setIsDraggingFiles(true);
        } else if (payload.type === "leave") {
          setIsDraggingFiles(false);
        } else if (payload.type === "drop") {
          setIsDraggingFiles(false);
          const supported = filterSupportedDropPaths(payload.paths);
          if (supported.length > 0) {
            const hdzPaths = supported.filter((p) =>
              p.toLowerCase().endsWith(".hdz"),
            );
            const regularPaths = supported.filter(
              (p) => !p.toLowerCase().endsWith(".hdz"),
            );
            if (regularPaths.length > 0) {
              void importPaths(regularPaths);
            }
            if (hdzPaths.length > 0) {
              void inspectAndImportHdzList(hdzPaths);
            }
          } else if (payload.paths.length > 0) {
            setStatusMessage(
              "Format berkas belum didukung. Pilih buku EPUB, PDF, MOBI, AZW3, DOCX, DOC, RTF, TXT, MD, HTML, FB2, komik, DjVu, XPS, OFD, PPTX, atau arsip HDZ.",
            );
          }
        }
      })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {
        // Non-fatal in preview environments
      });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [importPaths, inspectAndImportHdzList, setStatusMessage]);

  useEffect(() => {
    if (!statusMessage) return;
    const timer = window.setTimeout(() => setStatusMessage(null), 4000);
    return () => window.clearTimeout(timer);
  }, [statusMessage, setStatusMessage]);

  // Keep Android system status/navigation chrome color aligned with active Quiet Ivory theme
  useEffect(() => {
    const color =
      theme === "obsidian_dark"
        ? "#18181a"
        : theme === "paper_light"
          ? "#f6f6f4"
          : "#f3ede2";
    const meta = document.querySelector('meta[name="theme-color"]');
    if (meta) meta.setAttribute("content", color);
  }, [theme]);

  // Close mobile search bar when switching away from book grid routes
  useEffect(() => {
    if (!isMobile) {
      setMobileDrawerOpen(false);
      setMobileSearchOpen(false);
    }
  }, [isMobile]);

  // Android hardware/gesture Back button integration (closes overlays & returns to library)
  const hasBackLayer =
    Boolean(metadataModalBook) ||
    Boolean(kindleModalBook) ||
    Boolean(activeHdzConflict) ||
    mobileDrawerOpen ||
    mobileSearchOpen ||
    activeTabId !== "library";

  const pushedBackSentinelRef = useRef(false);
  useEffect(() => {
    if (!isMobile) return;
    if (hasBackLayer && !pushedBackSentinelRef.current) {
      window.history.pushState({ hareadBack: true }, "");
      pushedBackSentinelRef.current = true;
    } else if (!hasBackLayer) {
      pushedBackSentinelRef.current = false;
    }
  }, [hasBackLayer, isMobile]);

  useEffect(() => {
    if (!isMobile) return;
    const onPop = () => {
      if (metadataModalBook) {
        setMetadataModalBook(null);
      } else if (kindleModalBook) {
        setKindleModalBook(null);
      } else if (activeHdzConflict && !resolvingHdz) {
        setPendingHdzConflicts((prev) => prev.slice(1));
      } else if (mobileDrawerOpen) {
        setMobileDrawerOpen(false);
      } else if (mobileSearchOpen) {
        setMobileSearchOpen(false);
      } else if (activeTabId !== "library") {
        setActiveTab("library");
      } else {
        pushedBackSentinelRef.current = false;
        return;
      }
      pushedBackSentinelRef.current = false;
    };
    window.addEventListener("popstate", onPop);
    return () => window.removeEventListener("popstate", onPop);
  }, [
    activeHdzConflict,
    activeTabId,
    isMobile,
    kindleModalBook,
    metadataModalBook,
    mobileDrawerOpen,
    mobileSearchOpen,
    resolvingHdz,
    setActiveTab,
    setKindleModalBook,
    setMetadataModalBook,
  ]);

  const activeBookTab = useMemo(
    () => openTabs.find((t) => t.bookId === activeTabId) ?? null,
    [openTabs, activeTabId],
  );

  const baseBooks = useMemo(() => {
    if (activeNav === "trash") return deletedBooks;
    if (activeShelfId) return shelfBooks;
    if (activeNav === "favorites") return books.filter((b) => b.is_favorite);
    if (activeNav === "recent") {
      return [...books]
        .filter((b) => b.last_opened_at)
        .sort((x, y) =>
          (y.last_opened_at ?? "").localeCompare(x.last_opened_at ?? ""),
        );
    }
    return books;
  }, [activeNav, activeShelfId, books, deletedBooks, shelfBooks]);

  const displayedBooks = useMemo(() => {
    let list = baseBooks;
    if (activeNav !== "trash" && statusFilter !== "all") {
      list = list.filter((b) => {
        const pct = progressByBookId[b.id]?.percentage ?? 0;
        if (statusFilter === "unread") return pct <= 0;
        if (statusFilter === "finished") return pct >= 99.5;
        return pct > 0 && pct < 99.5;
      });
    }
    if (activeNav === "recent" && !activeShelfId) return list;
    const sorted = [...list];
    sorted.sort((x, y) => {
      if (activeNav !== "trash" && x.is_pinned !== y.is_pinned) {
        return x.is_pinned ? -1 : 1;
      }
      switch (sortBy) {
        case "opened":
          return (y.last_opened_at ?? "").localeCompare(x.last_opened_at ?? "");
        case "title":
          return x.title.localeCompare(y.title, undefined, {
            sensitivity: "base",
          });
        case "author":
          return x.author.localeCompare(y.author, undefined, {
            sensitivity: "base",
          });
        case "progress":
          return (
            (progressByBookId[y.id]?.percentage ?? 0) -
            (progressByBookId[x.id]?.percentage ?? 0)
          );
        default:
          return y.added_at.localeCompare(x.added_at);
      }
    });
    return sorted;
  }, [
    baseBooks,
    activeNav,
    activeShelfId,
    statusFilter,
    sortBy,
    progressByBookId,
  ]);

  const protocolOrigin = appInfo?.protocol_origin ?? "http://haread.localhost";

  // PDFs imported without an embedded cover get their first page rendered once.
  useEffect(() => {
    if (!isTauriRuntime()) return;
    const pending = books.filter(
      (b) =>
        b.format.toLowerCase() === "pdf" &&
        !b.cover_hash &&
        !coverAttemptedRef.current.has(b.id),
    );
    if (pending.length === 0) return;
    for (const b of pending) coverAttemptedRef.current.add(b.id);
    void (async () => {
      let created = false;
      for (const b of pending) {
        if (await generateMissingPdfCover(b.id, protocolOrigin)) created = true;
      }
      if (created) await refreshLibrary();
    })();
  }, [books, protocolOrigin, refreshLibrary]);

  // Build dynamic @font-face declarations for all imported local fonts
  const customFontsCss = useMemo(() => {
    if (customFonts.length === 0) return "";
    return customFonts
      .map((f) => {
        const url = buildHareadUrl(
          protocolOrigin,
          `font/${encodeURIComponent(f.file_name)}`,
        );
        const fmtHint =
          f.format === "woff2"
            ? "woff2"
            : f.format === "woff"
              ? "woff"
              : f.format === "otf"
                ? "opentype"
                : "truetype";
        const safeName = f.family_name.replace(/['"\\]/g, "");
        return `@font-face { font-family: '${safeName}'; src: url('${url}') format('${fmtHint}'); font-display: swap; }`;
      })
      .join("\n");
  }, [customFonts, protocolOrigin]);

  const themeLabel =
    theme === "obsidian_dark"
      ? "Obsidian Dark"
      : theme === "paper_light"
        ? "Paper Light"
        : "Warm Sepia";

  const handleCreateShelf = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newShelfName.trim()) return;
    await addShelf(newShelfName);
    setNewShelfName("");
    setCreatingShelf(false);
  };

  const isBookGridRoute =
    activeNav === "all" ||
    activeNav === "recent" ||
    activeNav === "favorites" ||
    activeNav === "trash" ||
    Boolean(activeShelfId);

  const isLibraryView = !activeBookTab;
  const showGridChrome = isLibraryView && isBookGridRoute;
  const ThemeIcon =
    theme === "obsidian_dark" ? Moon : theme === "paper_light" ? Sun : Coffee;

  const syncCfg = syncConfigView?.config;
  const syncActive = Boolean(syncCfg && syncCfg.provider !== "none");
  const syncDotColor = !syncActive
    ? null
    : syncCfg?.needs_reauth
      ? "var(--hr-amber)"
      : syncCfg?.last_error
        ? "var(--hr-red)"
        : syncCfg?.last_sync_at
          ? "var(--hr-green)"
          : "var(--hr-text-muted)";

  const emptyTitle =
    activeNav === "trash"
      ? "Sampah kosong"
      : searchQuery.trim()
        ? `Tidak ada hasil untuk “${searchQuery.trim()}”`
        : activeNav === "favorites"
          ? "Belum ada buku favorit"
          : activeNav === "recent"
            ? "Belum ada riwayat bacaan"
            : activeShelfId
              ? "Rak ini masih kosong"
              : "Perpustakaan Anda masih kosong";
  const emptyHint =
    activeNav === "trash"
      ? "Buku yang Anda hapus akan muncul di sini sebelum dihapus permanen."
      : searchQuery.trim()
        ? "Coba kata kunci lain, atau hapus pencarian."
        : activeNav === "favorites"
          ? "Tandai buku dengan ikon hati lewat menu ••• pada sampulnya."
          : activeNav === "recent"
            ? "Buku yang Anda buka akan tampil di sini."
              : activeShelfId
                ? "Tambahkan buku ke rak ini lewat menu ••• pada sampulnya."
                : isMobile
                  ? "Ketuk tombol Impor di kanan atas untuk menambahkan buku pertama Anda."
                  : "Seret berkas ke jendela ini, atau impor buku pertama Anda.";

  const activeMobileTitle = activeShelfId
    ? shelves.find((s) => s.id === activeShelfId)?.name || "Rak"
    : activeNav === "notes"
      ? "Catatan"
      : activeNav === "vocab"
        ? "Kosakata"
        : activeNav === "catalog"
          ? "Katalog Buku"
          : activeNav === "stats"
            ? "Statistik Baca"
            : activeNav === "sync"
              ? "Cloud & Sinkron"
              : activeNav === "settings"
                ? "Pengaturan"
                : activeNav === "trash"
                  ? "Sampah"
                  : activeNav === "favorites"
                    ? "Favorit"
                    : activeNav === "recent"
                      ? "Terakhir Dibaca"
                      : "haread";

  const MOBILE_BOTTOM_NAV: {
    id: NavSection | "menu";
    label: string;
    icon: React.ReactNode;
    active: boolean;
  }[] = [
    {
      id: "all",
      label: "Buku",
      icon: <Library className="h-[19px] w-[19px]" />,
      active:
        Boolean(activeShelfId) ||
        activeNav === "all" ||
        activeNav === "recent" ||
        activeNav === "favorites",
    },
    {
      id: "notes",
      label: "Catatan",
      icon: <Highlighter className="h-[19px] w-[19px]" />,
      active: !activeShelfId && activeNav === "notes",
    },
    {
      id: "vocab",
      label: "Kosakata",
      icon: <BookMarked className="h-[19px] w-[19px]" />,
      active: !activeShelfId && activeNav === "vocab",
    },
    {
      id: "catalog",
      label: "Katalog",
      icon: <Globe className="h-[19px] w-[19px]" />,
      active: !activeShelfId && activeNav === "catalog",
    },
    {
      id: "menu",
      label: "Menu",
      icon: <Menu className="h-[19px] w-[19px]" />,
      active:
        mobileDrawerOpen ||
        (!activeShelfId &&
          (activeNav === "stats" ||
            activeNav === "sync" ||
            activeNav === "settings" ||
            activeNav === "trash")),
    },
  ];

  const renderBook = (book: (typeof displayedBooks)[number]) => (
    <BookCard
      key={book.id}
      book={book}
      viewMode={viewMode}
      protocolOrigin={protocolOrigin}
      progress={progressByBookId[book.id]}
      shelves={shelves}
      isTrash={activeNav === "trash"}
      onOpen={(id) => void openBookInTab(id)}
      onToggleFavorite={(b) => void toggleFavorite(b)}
      onTogglePinned={(b) => void togglePinned(b)}
      onToggleFinished={(id, done) =>
        void setBookReadStatus(id, done ? "unread" : "finished")
      }
      onEditMetadata={(b) => setMetadataModalBook(b)}
      onSendToKindle={(b) => setKindleModalBook(b)}
      onExportHdz={(id) => void exportHdzPackage(id)}
      onMoveToTrash={(id) => void moveToTrash(id)}
      onRestore={(id) => void restoreFromTrash(id)}
      onDeletePermanent={(id) => void deletePermanently(id)}
      onAssignShelf={(sid, bid) => void addBookToShelf(sid, bid)}
    />
  );

  return (
    <div
      className="relative flex h-full w-full flex-col select-none"
      style={{ backgroundColor: "var(--hr-bg)", color: "var(--hr-text)" }}
    >
      {/* Dynamic Custom Local Fonts & Global User CSS Injection */}
      {customFontsCss && (
        <style data-haread-custom-fonts="true">{customFontsCss}</style>
      )}
      {settings.custom_app_css && (
        <style data-haread-app-css="true">{settings.custom_app_css}</style>
      )}
      {settings.custom_book_css && (
        <style data-haread-global-book-css="true">
          {settings.custom_book_css}
        </style>
      )}

      {/* Quiet Ivory Startup Intro Screen */}
      {showSplash && (
        <SplashIntro
          theme={theme}
          ready={appBootReady}
          onDone={() => setShowSplash(false)}
        />
      )}

      {/* Native OS Drag-and-Drop Overlay */}
      {isDraggingFiles && (
        <div
          className="pointer-events-none fixed inset-0 z-50 flex items-center justify-center"
          style={{ backgroundColor: "rgba(0, 0, 0, 0.55)" }}
        >
          <div
            className="flex flex-col items-center gap-3 rounded-2xl border-2 border-dashed px-12 py-10 text-center"
            style={{
              backgroundColor: "var(--hr-elevated)",
              borderColor: "var(--hr-text-muted)",
              color: "var(--hr-text)",
              boxShadow: "var(--hr-shadow)",
            }}
          >
            <Upload className="h-8 w-8" />
            <div className="text-[15px] font-semibold">
              Lepaskan berkas untuk menambahkannya ke perpustakaan
            </div>
            <div className="text-xs" style={{ color: "var(--hr-text-muted)" }}>
              EPUB · PDF · MOBI/AZW3 · DOCX · RTF · Komik · DjVu · XPS · PPTX · TXT · HDZ
            </div>
          </div>
        </div>
      )}

      {/* Header (hidden on mobile when actively reading so Reader owns full immersive screen) */}
      {!(isMobile && activeBookTab) && isMobile ? (
        <header className="hr-safe-top hr-safe-x shrink-0">
          {mobileSearchOpen && showGridChrome ? (
            <div className="flex h-14 items-center gap-2 px-3">
              <button
                type="button"
                onClick={() => {
                  setMobileSearchOpen(false);
                  if (searchQuery) void setSearchQuery("");
                }}
                title="Tutup pencarian"
                className="hr-icon-btn shrink-0"
                style={{ width: 40, height: 40 }}
              >
                <X className="h-5 w-5" />
              </button>
              <label
                className="flex h-10 min-w-0 flex-1 items-center gap-2 rounded-full px-3.5"
                style={{ backgroundColor: "var(--hr-surface)" }}
              >
                <Search
                  className="h-4 w-4 shrink-0"
                  style={{ color: "var(--hr-text-faint)" }}
                />
                <input
                  autoFocus
                  value={searchQuery}
                  onChange={(e) => void setSearchQuery(e.target.value)}
                  placeholder="Cari judul, penulis…"
                  className="min-w-0 flex-1 bg-transparent text-[14px] outline-none placeholder:text-[var(--hr-text-faint)]"
                  style={{ color: "var(--hr-text)" }}
                />
                {searchQuery && (
                  <button
                    type="button"
                    onClick={() => void setSearchQuery("")}
                    style={{ color: "var(--hr-text-faint)" }}
                    title="Hapus"
                  >
                    <X className="h-4 w-4" />
                  </button>
                )}
              </label>
            </div>
          ) : (
            <div className="flex h-14 items-center justify-between gap-2 px-4">
              <button
                type="button"
                onClick={() => {
                  setActiveTab("library");
                  setActiveNav("all");
                }}
                className={
                  activeMobileTitle === "haread"
                    ? "inline-flex min-w-0 items-center gap-2 truncate text-[23px] leading-none italic"
                    : "min-w-0 truncate text-[19px] font-semibold leading-none"
                }
                style={
                  activeMobileTitle === "haread"
                    ? {
                        fontFamily:
                          '"Iowan Old Style", "Palatino Linotype", Palatino, Georgia, serif',
                        letterSpacing: "-0.02em",
                        color: "var(--hr-text)",
                      }
                    : { color: "var(--hr-text)" }
                }
              >
                {activeMobileTitle === "haread" && (
                  <BrandMark theme={theme} size={22} />
                )}
                <span className="truncate">{activeMobileTitle}</span>
              </button>

              <div className="flex shrink-0 items-center gap-0.5">
                {showGridChrome && (
                  <button
                    type="button"
                    onClick={() => setMobileSearchOpen(true)}
                    title="Cari buku"
                    className="hr-icon-btn"
                    style={{ width: 40, height: 40 }}
                  >
                    <Search className="h-[19px] w-[19px]" />
                  </button>
                )}

                <button
                  type="button"
                  disabled={syncing}
                  onClick={() => {
                    if (!syncActive) {
                      setActiveTab("library");
                      setActiveNav("sync");
                    } else {
                      void runSyncNow();
                    }
                  }}
                  title={
                    syncActive
                      ? syncCfg?.last_sync_status || "Sinkronkan sekarang"
                      : "Cloud & Sinkronisasi"
                  }
                  className="hr-icon-btn relative"
                  style={{ width: 40, height: 40 }}
                >
                  <RefreshCw
                    className={`h-[18px] w-[18px] ${syncing ? "animate-spin" : ""}`}
                  />
                  {syncDotColor && (
                    <span
                      className="absolute right-2.5 bottom-2.5 h-2 w-2 rounded-full"
                      style={{ backgroundColor: syncDotColor }}
                    />
                  )}
                </button>

                <button
                  type="button"
                  onClick={cycleTheme}
                  title={`Tema: ${themeLabel}`}
                  className="hr-icon-btn"
                  style={{ width: 40, height: 40 }}
                >
                  <ThemeIcon className="h-[19px] w-[19px]" />
                </button>

                <div ref={importRef} className="relative ml-1">
                  <button
                    type="button"
                    disabled={importing}
                    onClick={() => setImportMenuOpen((v) => !v)}
                    className="hr-btn-primary-sm h-9 px-3 text-[12.5px] disabled:opacity-60"
                    title="Impor buku atau paket .hdz"
                  >
                    <Plus className="h-4 w-4" />
                    <span>{importing ? "…" : "Impor"}</span>
                  </button>
                  {importMenuOpen && (
                    <div className="hr-menu absolute top-11 right-0 z-50">
                      <button
                        type="button"
                        className="hr-menu-item py-2.5"
                        onClick={() => {
                          setImportMenuOpen(false);
                          void importViaDialog();
                        }}
                      >
                        <FilePlus2 className="h-4 w-4" />
                        Impor buku
                      </button>
                      <button
                        type="button"
                        className="hr-menu-item py-2.5"
                        onClick={() => {
                          setImportMenuOpen(false);
                          void handlePickAndImportHdz();
                        }}
                      >
                        <Package className="h-4 w-4" />
                        Impor paket .hdz
                      </button>
                    </div>
                  )}
                </div>
              </div>
            </div>
          )}
        </header>
      ) : !(isMobile && activeBookTab) ? (
        <header className="flex h-14 shrink-0 items-center gap-3 px-3">
        <button
          type="button"
          onClick={toggleSidebar}
          title="Tampilkan / sembunyikan sidebar"
          className="hr-icon-btn"
          style={{ width: 38, height: 38 }}
        >
          <PanelLeft className="h-5 w-5" />
        </button>

        <button
          type="button"
          onClick={() => {
            setActiveTab("library");
            setActiveNav("all");
          }}
          className="inline-flex shrink-0 items-center gap-2.5 px-1 text-[25px] leading-none italic"
          style={{
            fontFamily:
              '"Iowan Old Style", "Palatino Linotype", Palatino, Georgia, serif',
            letterSpacing: "-0.02em",
            color: "var(--hr-text)",
          }}
          title="Ke Pustaka"
        >
          <BrandMark theme={theme} size={24} />
          <span>haread</span>
        </button>

        {openTabs.length > 0 && (
          <div className="ml-2 flex min-w-0 max-w-[48%] items-center gap-1.5 overflow-x-auto">
            <button
              type="button"
              onClick={() => setActiveTab("library")}
              className="flex h-8 shrink-0 items-center gap-2 rounded-full px-4 text-[13px] font-medium"
              style={{
                backgroundColor:
                  activeTabId === "library"
                    ? "var(--hr-selected)"
                    : "transparent",
                color:
                  activeTabId === "library"
                    ? "var(--hr-text)"
                    : "var(--hr-text-muted)",
              }}
            >
              <Library className="h-4 w-4" />
              Pustaka
            </button>
            {openTabs.map((tab) => {
              const isActive = activeTabId === tab.bookId;
              return (
                <div
                  key={tab.bookId}
                  className="flex h-8 max-w-52 shrink-0 items-center gap-1 rounded-full pr-1.5 pl-4 text-[13px]"
                  style={{
                    backgroundColor: isActive
                      ? "var(--hr-selected)"
                      : "transparent",
                    color: isActive ? "var(--hr-text)" : "var(--hr-text-muted)",
                  }}
                >
                  <button
                    type="button"
                    onClick={() => setActiveTab(tab.bookId)}
                    className="min-w-0 flex-1 truncate text-left"
                    title={tab.session.metadata.title}
                  >
                    {tab.session.metadata.title}
                  </button>
                  <button
                    type="button"
                    onClick={() => void closeBookTab(tab.bookId)}
                    className="flex h-5 w-5 items-center justify-center rounded-full hover:bg-[var(--hr-hover)]"
                    title="Tutup tab"
                  >
                    <X className="h-3 w-3" />
                  </button>
                </div>
              );
            })}
          </div>
        )}

        <div className="flex min-w-0 flex-1 items-center justify-center">
          {showGridChrome && (
            <label
              className="flex h-10 w-full max-w-[420px] items-center gap-2 rounded-full px-4"
              style={{ backgroundColor: "var(--hr-surface)" }}
            >
              <Search
                className="h-4 w-4 shrink-0"
                style={{ color: "var(--hr-text-faint)" }}
              />
              <input
                value={searchQuery}
                onChange={(e) => void setSearchQuery(e.target.value)}
                placeholder="Cari judul, penulis, atau ISBN"
                className="min-w-0 flex-1 bg-transparent text-[14px] outline-none placeholder:text-[var(--hr-text-faint)]"
                style={{ color: "var(--hr-text)" }}
              />
              {searchQuery && (
                <button
                  type="button"
                  onClick={() => void setSearchQuery("")}
                  style={{ color: "var(--hr-text-faint)" }}
                  title="Hapus pencarian"
                >
                  <X className="h-4 w-4" />
                </button>
              )}
            </label>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1">
          {showGridChrome && (
            <div ref={sortRef} className="relative">
              <button
                type="button"
                onClick={() => setSortOpen((v) => !v)}
                title="Urutkan"
                className="hr-icon-btn"
                data-active={sortOpen}
                style={{ width: 38, height: 38 }}
              >
                <ArrowUpDown className="h-5 w-5" />
              </button>
              {sortOpen && (
                <div className="hr-menu absolute top-11 right-0">
                  {SORT_OPTIONS.map((opt) => (
                    <button
                      key={opt.id}
                      type="button"
                      className="hr-menu-item"
                      onClick={() => {
                        setSortBy(opt.id);
                        setSortOpen(false);
                      }}
                    >
                      <span className="flex h-4 w-4 items-center justify-center">
                        {sortBy === opt.id && <Check className="h-4 w-4" />}
                      </span>
                      {opt.label}
                    </button>
                  ))}
                </div>
              )}
            </div>
          )}

          <button
            type="button"
            disabled={syncing}
            onClick={() => {
              if (!syncActive) {
                setActiveTab("library");
                setActiveNav("sync");
              } else {
                void runSyncNow();
              }
            }}
            title={
              syncActive
                ? syncCfg?.last_sync_status || "Sinkronkan sekarang"
                : "Atur Cloud & Sinkronisasi"
            }
            className="hr-icon-btn relative"
            style={{ width: 38, height: 38 }}
          >
            <RefreshCw
              className={`h-[18px] w-[18px] ${syncing ? "animate-spin" : ""}`}
            />
            {syncDotColor && (
              <span
                className="absolute right-2 bottom-2 h-2 w-2 rounded-full"
                style={{ backgroundColor: syncDotColor }}
              />
            )}
          </button>

          <button
            type="button"
            onClick={() => setCommandPaletteOpen(true)}
            title="Palet perintah (Ctrl+K)"
            className="hr-icon-btn"
            style={{ width: 38, height: 38 }}
          >
            <Command className="h-5 w-5" />
          </button>

          {appLockStatus?.enabled && appLockStatus.has_secret && (
            <button
              type="button"
              onClick={() => setAppLocked(true)}
              title="Kunci aplikasi sekarang"
              className="hr-icon-btn"
              style={{ width: 38, height: 38 }}
            >
              <Lock className="h-[18px] w-[18px]" />
            </button>
          )}

          <button
            type="button"
            onClick={cycleTheme}
            title={`Tema: ${themeLabel} (klik untuk mengganti)`}
            className="hr-icon-btn"
            style={{ width: 38, height: 38 }}
          >
            <ThemeIcon className="h-5 w-5" />
          </button>

          <div ref={importRef} className="relative ml-2 flex items-center">
            <button
              type="button"
              disabled={importing}
              onClick={() => void importViaDialog()}
              className="hr-btn-primary disabled:opacity-60"
              style={{ borderRadius: "999px 0 0 999px", paddingRight: 14 }}
            >
              {importing ? "Mengimpor…" : "Impor"}
            </button>
            <button
              type="button"
              onClick={() => setImportMenuOpen((v) => !v)}
              title="Opsi impor"
              className="hr-btn-primary"
              style={{
                borderRadius: "0 999px 999px 0",
                padding: "0 10px 0 8px",
                borderLeft:
                  "1px solid color-mix(in srgb, var(--hr-accent-fg) 25%, transparent)",
              }}
            >
              <ChevronDown className="h-4 w-4" />
            </button>
            {importMenuOpen && (
              <div className="hr-menu absolute top-11 right-0">
                <button
                  type="button"
                  className="hr-menu-item"
                  onClick={() => {
                    setImportMenuOpen(false);
                    void importViaDialog();
                  }}
                >
                  <FilePlus2 className="h-4 w-4" />
                  Impor buku
                </button>
                <button
                  type="button"
                  className="hr-menu-item"
                  onClick={() => {
                    setImportMenuOpen(false);
                    void handlePickAndImportHdz();
                  }}
                >
                  <Package className="h-4 w-4" />
                  Impor paket .hdz
                </button>
              </div>
            )}
          </div>
        </div>
        </header>
      ) : null}

      {/* Reader or Library */}
      {activeBookTab ? (
        <ReaderWorkspace
          tab={activeBookTab}
          webSearchUrl={settings.web_search_url}
        />
      ) : (
        <div className="flex min-h-0 flex-1">
          {!isMobile && sidebarOpen && (
            <aside className="flex w-60 shrink-0 flex-col overflow-y-auto pt-2 pr-3 pb-3">
              <nav className="flex flex-col gap-0.5">
                {MAIN_NAV.map((item) => {
                  const active = !activeShelfId && activeNav === item.id;
                  return (
                    <button
                      key={item.id}
                      type="button"
                      onClick={() => setActiveNav(item.id)}
                      className="hr-nav-item"
                      data-active={active}
                    >
                      {item.icon}
                      <span className="flex-1 truncate">{item.label}</span>
                      {item.id === "trash" && deletedBooks.length > 0 && (
                        <span
                          className="text-xs tabular-nums"
                          style={{ color: "var(--hr-text-faint)" }}
                        >
                          {deletedBooks.length}
                        </span>
                      )}
                    </button>
                  );
                })}
              </nav>

              <div className="mt-4 flex flex-col gap-0.5">
                <div
                  className="mx-4 mb-2 border-t"
                  style={{ borderColor: "var(--hr-border-subtle)" }}
                />
                <button
                  type="button"
                  onClick={() => setShelvesOpen((v) => !v)}
                  className="hr-nav-item"
                  style={{ fontWeight: 600, color: "var(--hr-text)" }}
                >
                  <span className="min-w-0 flex-1 truncate">Rak Buku</span>
                  <ChevronDown
                    className="h-4 w-4 transition-transform"
                    style={{
                      transform: shelvesOpen ? "none" : "rotate(-90deg)",
                      color: "var(--hr-text-muted)",
                    }}
                  />
                </button>

                {shelvesOpen && (
                  <>
                    {shelves.map((shelf) => {
                      const active = activeShelfId === shelf.id;
                      return (
                        <div
                          key={shelf.id}
                          className="hr-nav-item group"
                          data-active={active}
                          style={{ paddingRight: 8 }}
                        >
                          <button
                            type="button"
                            onClick={() => void selectShelf(shelf.id)}
                            className="min-w-0 flex-1 truncate text-left"
                            style={{ color: "inherit", fontWeight: "inherit" }}
                          >
                            {shelf.name}
                          </button>
                          <button
                            type="button"
                            onClick={() => void removeShelf(shelf.id)}
                            title="Hapus rak"
                            className="flex h-6 w-6 items-center justify-center rounded-full opacity-0 transition-opacity group-hover:opacity-100 hover:bg-[var(--hr-hover)]"
                            style={{ color: "var(--hr-text-muted)" }}
                          >
                            <X className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      );
                    })}

                    {creatingShelf ? (
                      <form
                        onSubmit={(e) => void handleCreateShelf(e)}
                        className="px-4 py-1"
                      >
                        <input
                          autoFocus
                          value={newShelfName}
                          onChange={(e) => setNewShelfName(e.target.value)}
                          onBlur={() => {
                            if (!newShelfName.trim()) setCreatingShelf(false);
                          }}
                          placeholder="Nama rak"
                          className="h-9 w-full rounded-full px-4 text-[13px] outline-none"
                          style={{
                            backgroundColor: "var(--hr-surface)",
                            color: "var(--hr-text)",
                          }}
                        />
                      </form>
                    ) : (
                      <button
                        type="button"
                        onClick={() => setCreatingShelf(true)}
                        className="hr-nav-item"
                      >
                        <Plus className="h-[18px] w-[18px]" />
                        <span className="min-w-0 flex-1 truncate">Rak Baru</span>
                      </button>
                    )}
                  </>
                )}
              </div>

              <div className="mt-auto flex flex-col gap-0.5 pt-4">
                <div
                  className="mx-4 mb-2 border-t"
                  style={{ borderColor: "var(--hr-border-subtle)" }}
                />
                {FOOTER_NAV.map((item) => {
                  const active = !activeShelfId && activeNav === item.id;
                  return (
                    <button
                      key={item.id}
                      type="button"
                      onClick={() => setActiveNav(item.id)}
                      className="hr-nav-item"
                      data-active={active}
                    >
                      {item.icon}
                      <span className="min-w-0 flex-1 truncate">
                        {item.label}
                      </span>
                    </button>
                  );
                })}
              </div>
            </aside>
          )}

          <main className="flex min-w-0 flex-1 flex-col overflow-hidden">
            {/* Compact Mobile Bookshelf Sub-Bar */}
            {isMobile && showGridChrome && (
              <div className="flex shrink-0 items-center justify-between gap-2 px-4 pt-1 pb-2">
                <div className="flex min-w-0 items-center gap-2">
                  <span
                    className="shrink-0 text-[12px] tabular-nums"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    {displayedBooks.length} buku
                  </span>
                  {activeNav !== "trash" && (
                    <select
                      value={statusFilter}
                      onChange={(e) =>
                        setStatusFilter(e.target.value as LibraryStatusFilter)
                      }
                      title="Filter status baca"
                      className="h-8 cursor-pointer rounded-full px-2.5 text-[12px] outline-none"
                      style={{
                        backgroundColor: "var(--hr-surface)",
                        color: "var(--hr-text)",
                      }}
                    >
                      {STATUS_OPTIONS.map((opt) => (
                        <option
                          key={opt.id}
                          value={opt.id}
                          style={{
                            backgroundColor: "var(--hr-elevated)",
                            color: "var(--hr-text)",
                          }}
                        >
                          {opt.label}
                        </option>
                      ))}
                    </select>
                  )}
                </div>

                <div className="flex shrink-0 items-center gap-1">
                  <div ref={sortRef} className="relative">
                    <button
                      type="button"
                      onClick={() => setSortOpen((v) => !v)}
                      title="Urutkan"
                      className="hr-icon-btn"
                      data-active={sortOpen}
                      style={{ width: 34, height: 34 }}
                    >
                      <ArrowUpDown className="h-4 w-4" />
                    </button>
                    {sortOpen && (
                      <div className="hr-menu absolute top-10 right-0 z-50">
                        {SORT_OPTIONS.map((opt) => (
                          <button
                            key={opt.id}
                            type="button"
                            className="hr-menu-item py-2.5"
                            onClick={() => {
                              setSortBy(opt.id);
                              setSortOpen(false);
                            }}
                          >
                            <span className="flex h-4 w-4 items-center justify-center">
                              {sortBy === opt.id && (
                                <Check className="h-4 w-4" />
                              )}
                            </span>
                            {opt.label}
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                  <button
                    type="button"
                    onClick={() =>
                      setViewMode(viewMode === "grid" ? "list" : "grid")
                    }
                    title={
                      viewMode === "grid"
                        ? "Ganti ke tampilan daftar"
                        : "Ganti ke tampilan sampul"
                    }
                    className="hr-icon-btn"
                    style={{ width: 34, height: 34 }}
                  >
                    {viewMode === "grid" ? (
                      <List className="h-4 w-4" />
                    ) : (
                      <LayoutGrid className="h-4 w-4" />
                    )}
                  </button>
                </div>
              </div>
            )}

            {activeNav === "notes" && !activeShelfId ? (
              <NotesWorkspace
                books={books}
                globalTags={settings.note_tags}
                protocolOrigin={protocolOrigin}
                onAddGlobalTag={addGlobalNoteTag}
                onJumpToLocation={(bid, target) =>
                  void openBookAtLocation(bid, target)
                }
                onStatus={(msg) => setStatusMessage(msg)}
              />
            ) : activeNav === "vocab" && !activeShelfId ? (
              <VocabWorkspace
                books={books}
                onOpenBook={(bid) => void openBookInTab(bid)}
                onStatus={(msg) => setStatusMessage(msg)}
              />
            ) : activeNav === "catalog" && !activeShelfId ? (
              <OpdsCatalogWorkspace
                onBookImported={refreshLibrary}
                onStatus={(msg) => setStatusMessage(msg)}
              />
            ) : activeNav === "stats" && !activeShelfId ? (
              <div className="flex-1 overflow-y-auto p-4 sm:p-6">
                <StatsDashboard
                  books={books}
                  dailyGoalMinutes={settings.daily_goal_minutes}
                  onOpenBook={(bid) => void openBookInTab(bid)}
                />
              </div>
            ) : activeNav === "sync" && !activeShelfId ? (
              <CloudSyncWorkspace />
            ) : activeNav === "settings" && !activeShelfId ? (
              <div className="flex-1 overflow-y-auto p-4 sm:p-6">
                <SettingsPanel
                  theme={theme}
                  settings={settings}
                  appInfo={appInfo}
                  customFonts={customFonts}
                  onSetTheme={setTheme}
                  onUpdateSettings={updateSettings}
                  onRefreshFonts={refreshCustomFonts}
                  onRefreshLibrary={refreshLibrary}
                  onStatus={(msg) => setStatusMessage(msg)}
                  onAppLockChanged={(st) => setAppLockStatus(st)}
                  onLockNow={() => setAppLocked(true)}
                />
              </div>
            ) : displayedBooks.length === 0 ? (
              <div className="flex flex-1 flex-col items-center justify-center px-6 pb-16 text-center">
                <div
                  className="mb-5 flex h-16 w-16 items-center justify-center rounded-full"
                  style={{
                    backgroundColor: "var(--hr-surface)",
                    color: "var(--hr-text-muted)",
                  }}
                >
                  <Library className="h-7 w-7" />
                </div>
                <h1 className="text-lg font-semibold">{emptyTitle}</h1>
                <p
                  className="mt-1.5 max-w-sm text-sm leading-relaxed"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {emptyHint}
                </p>
                {activeNav !== "trash" &&
                  !searchQuery.trim() &&
                  !activeShelfId &&
                  activeNav === "all" && (
                    <button
                      type="button"
                      onClick={() => void importViaDialog()}
                      className="hr-btn-primary mt-6"
                    >
                      <FilePlus2 className="h-4 w-4" />
                      Impor buku
                    </button>
                  )}
              </div>
            ) : (
              <div
                className={
                  isMobile
                    ? "flex-1 overflow-y-auto px-4 pt-2 pb-6"
                    : "flex-1 overflow-y-auto px-7 pt-3 pb-8"
                }
              >
                <div
                  className={
                    viewMode === "list" ? "flex flex-col gap-1" : "grid"
                  }
                  style={
                    viewMode === "grid"
                      ? isMobile
                        ? {
                            gridTemplateColumns:
                              "repeat(auto-fill, minmax(102px, 1fr))",
                            gap: "20px 12px",
                          }
                        : {
                            gridTemplateColumns: `repeat(auto-fill, minmax(${coverSize}px, 1fr))`,
                            gap: "30px 26px",
                          }
                      : viewMode === "card"
                        ? {
                            gridTemplateColumns: isMobile
                              ? "1fr"
                              : "repeat(auto-fill, minmax(340px, 1fr))",
                            gap: isMobile ? "10px" : "14px",
                          }
                        : undefined
                  }
                >
                  {displayedBooks.map(renderBook)}
                </div>
              </div>
            )}

            {!isMobile && showGridChrome && (
              <div className="flex h-12 shrink-0 items-center justify-end gap-5 px-6">
                <input
                  type="range"
                  min={110}
                  max={230}
                  step={2}
                  value={coverSize}
                  onChange={(e) => setCoverSize(Number(e.target.value))}
                  title="Ukuran sampul"
                  className="w-28"
                  disabled={viewMode !== "grid"}
                  style={{ opacity: viewMode === "grid" ? 1 : 0.35 }}
                />
                <span
                  className="text-[13px] tabular-nums"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Total {displayedBooks.length} buku
                </span>
                {activeNav !== "trash" && (
                  <select
                    value={statusFilter}
                    onChange={(e) =>
                      setStatusFilter(e.target.value as LibraryStatusFilter)
                    }
                    title="Filter status baca"
                    className="h-8 cursor-pointer rounded-md bg-transparent px-1 text-[13px] outline-none"
                    style={{ color: "var(--hr-text)" }}
                  >
                    {STATUS_OPTIONS.map((opt) => (
                      <option
                        key={opt.id}
                        value={opt.id}
                        style={{
                          backgroundColor: "var(--hr-elevated)",
                          color: "var(--hr-text)",
                        }}
                      >
                        {opt.label}
                      </option>
                    ))}
                  </select>
                )}
                <div className="flex items-center gap-0.5">
                  {(
                    [
                      {
                        id: "grid",
                        title: "Tampilan sampul",
                        Icon: LayoutGrid,
                      },
                      { id: "card", title: "Tampilan kartu", Icon: LayoutList },
                      { id: "list", title: "Tampilan daftar", Icon: List },
                    ] as const
                  ).map(({ id, title, Icon }) => (
                    <button
                      key={id}
                      type="button"
                      title={title}
                      onClick={() => setViewMode(id)}
                      className="hr-icon-btn"
                      data-active={viewMode === id}
                    >
                      <Icon className="h-[18px] w-[18px]" />
                    </button>
                  ))}
                </div>
              </div>
            )}
          </main>
        </div>
      )}

      {/* Quiet Ivory Mobile Bottom Navigation Bar */}
      {isMobile && isLibraryView && (
        <nav
          className="hr-safe-bottom hr-safe-x grid shrink-0 grid-cols-5 border-t"
          style={{
            backgroundColor: "var(--hr-tab-bar)",
            borderColor: "var(--hr-border-subtle)",
          }}
        >
          {MOBILE_BOTTOM_NAV.map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => {
                if (item.id === "menu") {
                  setMobileDrawerOpen(true);
                } else {
                  setMobileDrawerOpen(false);
                  setMobileSearchOpen(false);
                  setActiveNav(item.id);
                }
              }}
              className="flex min-h-[58px] flex-col items-center justify-center gap-1 text-[10.5px] transition-colors"
              style={{
                color: item.active
                  ? "var(--hr-text)"
                  : "var(--hr-text-muted)",
                fontWeight: item.active ? 600 : 500,
              }}
            >
              <span
                className="flex h-7 w-12 items-center justify-center rounded-full transition-colors"
                style={{
                  backgroundColor: item.active
                    ? "var(--hr-selected)"
                    : "transparent",
                }}
              >
                {item.icon}
              </span>
              <span className="truncate">{item.label}</span>
            </button>
          ))}
        </nav>
      )}

      {/* Quiet Ivory Mobile Slide-Over Drawer (Shelves, Favorites, Stats, Sync, Settings, Trash) */}
      {isMobile && mobileDrawerOpen && (
        <div
          className="hr-fade-in fixed inset-0 z-50 flex"
          style={{ backgroundColor: "rgba(0, 0, 0, 0.48)" }}
          onClick={() => setMobileDrawerOpen(false)}
        >
          <aside
            className="hr-drawer-left hr-safe-top hr-safe-bottom flex h-full w-[min(82vw,300px)] flex-col overflow-y-auto pr-3 pb-4"
            style={{
              backgroundColor: "var(--hr-surface)",
              color: "var(--hr-text)",
              boxShadow: "var(--hr-shadow)",
            }}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between px-4 pt-3 pb-2">
              <span
                className="inline-flex items-center gap-2 text-[22px] italic"
                style={{
                  fontFamily:
                    '"Iowan Old Style", "Palatino Linotype", Palatino, Georgia, serif',
                  letterSpacing: "-0.02em",
                }}
              >
                <BrandMark theme={theme} size={22} />
                <span>haread</span>
              </span>
              <button
                type="button"
                onClick={() => setMobileDrawerOpen(false)}
                className="hr-icon-btn"
                style={{ width: 36, height: 36 }}
                title="Tutup menu"
              >
                <X className="h-5 w-5" />
              </button>
            </div>

            <nav className="flex flex-col gap-0.5 pt-1">
              {MAIN_NAV.map((item) => {
                const active = !activeShelfId && activeNav === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => {
                      setActiveNav(item.id);
                      setMobileDrawerOpen(false);
                    }}
                    className="hr-nav-item"
                    style={{ height: 44 }}
                    data-active={active}
                  >
                    {item.icon}
                    <span className="flex-1 truncate">{item.label}</span>
                    {item.id === "trash" && deletedBooks.length > 0 && (
                      <span
                        className="text-xs tabular-nums"
                        style={{ color: "var(--hr-text-faint)" }}
                      >
                        {deletedBooks.length}
                      </span>
                    )}
                  </button>
                );
              })}
            </nav>

            <div className="mt-4 flex flex-col gap-0.5">
              <button
                type="button"
                onClick={() => setShelvesOpen((v) => !v)}
                className="hr-nav-item"
                style={{ height: 42, fontWeight: 600, color: "var(--hr-text)" }}
              >
                <span className="flex-1">Rak Buku</span>
                <ChevronDown
                  className="h-4 w-4 transition-transform"
                  style={{
                    transform: shelvesOpen ? "none" : "rotate(-90deg)",
                    color: "var(--hr-text-muted)",
                  }}
                />
              </button>

              {shelvesOpen && (
                <>
                  {shelves.map((shelf) => {
                    const active = activeShelfId === shelf.id;
                    return (
                      <div
                        key={shelf.id}
                        className="hr-nav-item"
                        data-active={active}
                        style={{ height: 42, paddingRight: 8 }}
                      >
                        <button
                          type="button"
                          onClick={() => {
                            void selectShelf(shelf.id);
                            setMobileDrawerOpen(false);
                          }}
                          className="min-w-0 flex-1 truncate text-left"
                          style={{ color: "inherit", fontWeight: "inherit" }}
                        >
                          {shelf.name}
                        </button>
                        <button
                          type="button"
                          onClick={() => void removeShelf(shelf.id)}
                          title="Hapus rak"
                          className="flex h-8 w-8 items-center justify-center rounded-full hover:bg-[var(--hr-hover)]"
                          style={{ color: "var(--hr-text-muted)" }}
                        >
                          <X className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    );
                  })}

                  {creatingShelf ? (
                    <form
                      onSubmit={(e) => void handleCreateShelf(e)}
                      className="px-4 py-1.5"
                    >
                      <input
                        autoFocus
                        value={newShelfName}
                        onChange={(e) => setNewShelfName(e.target.value)}
                        onBlur={() => {
                          if (!newShelfName.trim()) setCreatingShelf(false);
                        }}
                        placeholder="Nama rak"
                        className="h-10 w-full rounded-full px-4 text-[13px] outline-none"
                        style={{
                          backgroundColor: "var(--hr-bg)",
                          color: "var(--hr-text)",
                        }}
                      />
                    </form>
                  ) : (
                    <button
                      type="button"
                      onClick={() => setCreatingShelf(true)}
                      className="hr-nav-item"
                      style={{ height: 42 }}
                    >
                      <Plus className="h-[18px] w-[18px]" />
                      Rak Baru
                    </button>
                  )}
                </>
              )}
            </div>

            {openTabs.length > 0 && (
              <div className="mt-4 flex flex-col gap-0.5">
                <div
                  className="px-5 pb-1 text-[11px] font-semibold tracking-wide uppercase"
                  style={{ color: "var(--hr-text-faint)" }}
                >
                  Sedang Dibuka
                </div>
                {openTabs.map((tab) => (
                  <div
                    key={tab.bookId}
                    className="hr-nav-item"
                    style={{ height: 40, paddingRight: 8 }}
                  >
                    <button
                      type="button"
                      onClick={() => {
                        setActiveTab(tab.bookId);
                        setMobileDrawerOpen(false);
                      }}
                      className="min-w-0 flex-1 truncate text-left"
                      style={{ color: "inherit" }}
                    >
                      {tab.session.metadata.title}
                    </button>
                    <button
                      type="button"
                      onClick={() => void closeBookTab(tab.bookId)}
                      className="flex h-7 w-7 items-center justify-center rounded-full"
                      style={{ color: "var(--hr-text-muted)" }}
                      title="Tutup"
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  </div>
                ))}
              </div>
            )}

            <div className="mt-auto flex flex-col gap-0.5 pt-4">
              {appLockStatus?.enabled && appLockStatus.has_secret && (
                <button
                  type="button"
                  onClick={() => {
                    setMobileDrawerOpen(false);
                    setAppLocked(true);
                  }}
                  className="hr-nav-item"
                  style={{ height: 44 }}
                >
                  <Lock className="h-[18px] w-[18px]" />
                  <span>Kunci Aplikasi</span>
                </button>
              )}
              {FOOTER_NAV.map((item) => {
                const active = !activeShelfId && activeNav === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => {
                      setActiveNav(item.id);
                      setMobileDrawerOpen(false);
                    }}
                    className="hr-nav-item"
                    style={{ height: 44 }}
                    data-active={active}
                  >
                    {item.icon}
                    <span className="min-w-0 flex-1 truncate">{item.label}</span>
                  </button>
                );
              })}
            </div>
          </aside>
        </div>
      )}

      {/* Status toast */}
      {statusMessage && (
        <div
          className={
            isMobile
              ? "pointer-events-none fixed bottom-[calc(4.75rem+env(safe-area-inset-bottom))] left-1/2 z-[70] max-w-[calc(100vw-2rem)] -translate-x-1/2 truncate rounded-full border px-4 py-2 text-[12.5px]"
              : "pointer-events-none fixed bottom-16 left-1/2 z-[70] max-w-[70%] -translate-x-1/2 truncate rounded-full border px-5 py-2.5 text-[13px]"
          }
          style={{
            backgroundColor: "var(--hr-elevated)",
            borderColor: "var(--hr-border)",
            color: "var(--hr-text)",
            boxShadow: "var(--hr-shadow)",
          }}
        >
          {statusMessage}
        </div>
      )}

      {/* .hdz duplicate resolution */}
      {activeHdzConflict && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center p-4"
          style={{ backgroundColor: "rgba(0, 0, 0, 0.55)" }}
          onClick={() =>
            !resolvingHdz && setPendingHdzConflicts((prev) => prev.slice(1))
          }
        >
          <div
            className="w-full max-w-md overflow-hidden rounded-2xl"
            style={{
              backgroundColor: "var(--hr-elevated)",
              color: "var(--hr-text)",
              boxShadow: "var(--hr-shadow)",
            }}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between px-5 pt-5 pb-2">
              <div className="flex items-center gap-2 text-[15px] font-semibold">
                <AlertTriangle
                  className="h-4 w-4"
                  style={{ color: "var(--hr-amber)" }}
                />
                <span>Buku ini sudah ada</span>
              </div>
              <button
                type="button"
                disabled={resolvingHdz}
                onClick={() => setPendingHdzConflicts((prev) => prev.slice(1))}
                className="hr-icon-btn"
                style={{ width: 28, height: 28 }}
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <div className="space-y-3 px-5 pb-4 text-[13px]">
              <p style={{ color: "var(--hr-text-muted)" }}>
                “{activeHdzConflict.book_title}” sudah ada di perpustakaan
                {activeHdzConflict.existing_book_title
                  ? ` sebagai “${activeHdzConflict.existing_book_title}”`
                  : ""}
                .
              </p>
              <div
                className="rounded-xl p-3 text-xs"
                style={{
                  backgroundColor: "var(--hr-surface)",
                  color: "var(--hr-text-muted)",
                }}
              >
                Isi paket: <strong>{activeHdzConflict.notes_count}</strong>{" "}
                catatan &amp; sorotan,{" "}
                <strong>{activeHdzConflict.bookmarks_count}</strong> bookmark,{" "}
                <strong>{activeHdzConflict.vocab_count}</strong> kosakata.
              </div>
              <p className="text-xs" style={{ color: "var(--hr-text-faint)" }}>
                Gabungkan untuk menambahkan anotasi tanpa duplikasi, atau lewati
                untuk membatalkan impor paket ini.
              </p>
            </div>
            <div className="flex items-center justify-end gap-2 px-5 pb-5">
              <button
                type="button"
                disabled={resolvingHdz}
                onClick={() => void handleResolveHdzConflict("skip")}
                className="h-9 rounded-full px-5 text-[13px] font-medium hover:bg-[var(--hr-hover)] disabled:opacity-50"
                style={{ color: "var(--hr-text-muted)" }}
              >
                Lewati
              </button>
              <button
                type="button"
                disabled={resolvingHdz}
                onClick={() => void handleResolveHdzConflict("merge")}
                className="hr-btn-primary disabled:opacity-60"
                style={{ height: 36 }}
              >
                {resolvingHdz ? "Menggabungkan…" : "Gabungkan"}
              </button>
            </div>
          </div>
        </div>
      )}

      {metadataModalBook && (
        <BookMetadataModal
          book={metadataModalBook}
          protocolOrigin={protocolOrigin}
          onClose={() => setMetadataModalBook(null)}
          onSaved={(updated) => applyUpdatedBook(updated)}
          onStatus={(msg) => setStatusMessage(msg)}
        />
      )}

      {kindleModalBook && (
        <SendToKindleModal
          book={kindleModalBook}
          protocolOrigin={protocolOrigin}
          onClose={() => setKindleModalBook(null)}
        />
      )}

      <CommandPalette
        onRequestImportHdz={() => void handlePickAndImportHdz()}
        lockEnabled={Boolean(appLockStatus?.enabled && appLockStatus.has_secret)}
        onLockNow={() => setAppLocked(true)}
      />

      {appLocked && appLockStatus?.enabled && (
        <AppLockOverlay
          mode={appLockStatus.mode}
          onUnlocked={() => {
            lastActivityRef.current = Date.now();
            setAppLocked(false);
          }}
        />
      )}
    </div>
  );
}

export default App;
