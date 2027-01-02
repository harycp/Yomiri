import { StartupAccessGate } from "./components/security/StartupAccessGate";
import { useLibraryLifecycle } from "./store/useLibraryLifecycle";
import { configurePdfRetention, releaseIdleResources } from "./lib/pdfRetention";
import { stopTransfers } from "./store/useTransfers";
import { useDiscovery, closeDiscovery, clearDiscovery, refreshOptions } from "./store/useDiscovery";
import { BookCollection } from "./components/library/BookCollection";
import { LibraryTools, DiscoveryWorkspace } from "./components/library/DiscoveryWorkspace";
import { UpdateNotice } from "./components/library/UpdateNotice";
import { librarySession } from "./lib/librarySession";
import { takeRestoreNotice } from "./store/restoreLibrary";
import { appLocale, countLabel, tr, type Message } from "./lib/i18n";
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  AlertTriangle,
  ArrowUpDown,
  BarChart3,
  BookMarked,
  Check,
  ChevronDown,
  Clock,
  HardDrive,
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
import { CommandPalette } from "./components/command/CommandPalette";
import { ContinueReading } from "./components/library/ContinueReading";
import { BookCard } from "./components/library/BookCard";
import { BookMetadataModal } from "./components/library/BookMetadataModal";
import { SendToKindleModal } from "./components/library/SendToKindleModal";
import { AppLockOverlay } from "./components/security/AppLockOverlay";
import { useIsMobile } from "./lib/useIsMobile";
import {
  type AppLockStatus,
  type HdzInspectReport,
  buildYomiriUrl,
  importBookHdzPath,
  inspectBookHdzPath,
  isTauriRuntime,
  onSyncUpdated,
  pickAndInspectHdz,
} from "./lib/tauri";
import {
  type LibrarySort,
  type LibraryStatusFilter,
  type NavSection,
  useYomiriStore,
} from "./store/useYomiriStore";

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

const StatsDashboard = lazy(() => import("./components/library/StatsDashboard").then(m => ({ default: m.StatsDashboard })));
const StorageWorkspace = lazy(() => import("./components/library/StorageWorkspace").then(m => ({ default: m.StorageWorkspace })));
const NotesWorkspace = lazy(() => import("./components/library/NotesWorkspace").then(m => ({ default: m.NotesWorkspace })));
const VocabWorkspace = lazy(() => import("./components/library/VocabWorkspace").then(m => ({ default: m.VocabWorkspace })));
const OpdsCatalogWorkspace = lazy(() => import("./components/library/OpdsCatalogWorkspace").then(m => ({ default: m.OpdsCatalogWorkspace })));
const SettingsPanel = lazy(() => import("./components/library/SettingsPanel").then(m => ({ default: m.SettingsPanel })));

const ReaderWorkspace = lazy(async () => {
  const reader = await import("./components/reader/ReaderWorkspace");
  return { default: reader.ReaderWorkspace };
});

const MAIN_NAV: { id: NavSection; label: Message; icon: React.ReactNode }[] = [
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

const FOOTER_NAV: { id: NavSection; label: Message; icon: React.ReactNode }[] =
  [
    {
      id: "stats",
      label: "Statistik Baca",
      icon: <BarChart3 className="h-[18px] w-[18px]" />,
    },
    {
      id: "sync",
      label: "Penyimpanan",
      icon: <HardDrive className="h-[18px] w-[18px]" />,
    },
    {
      id: "settings",
      label: "Pengaturan",
      icon: <Settings className="h-[18px] w-[18px]" />,
    },
  ];

const SORT_OPTIONS: { id: LibrarySort; label: Message }[] = [
  { id: "added", label: "Terakhir Ditambahkan" },
  { id: "opened", label: "Terakhir Dibuka" },
  { id: "title", label: "Judul A–Z" },
  { id: "author", label: "Penulis A–Z" },
  { id: "progress", label: "Progres Baca" },
];

const STATUS_OPTIONS: { id: LibraryStatusFilter; label: Message }[] = [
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
  return (
    <StartupAccessGate>
      {(status) => <LibraryApp initialLock={status} />}
    </StartupAccessGate>
  );
}

function LibraryApp({ initialLock }: { initialLock: AppLockStatus }) {
  const theme = useYomiriStore((s) => s.theme);
  const settings = useYomiriStore((s) => s.settings);
  const idlePdfs=settings.typography.reader_options?.idlePdfs;
  useEffect(()=>configurePdfRetention(idlePdfs),[idlePdfs]);
  const customFonts = useYomiriStore((s) => s.customFonts);
  const activeNav = useYomiriStore((s) => s.activeNav);
  const activeShelfId = useYomiriStore((s) => s.activeShelfId);
  const sidebarOpen = useYomiriStore((s) => s.sidebarOpen);
  const viewMode = useYomiriStore((s) => s.viewMode);
  const coverSize = useYomiriStore((s) => s.coverSize);
  const sortBy = useYomiriStore((s) => s.sortBy);
  const statusFilter = useYomiriStore((s) => s.statusFilter);
  const searchQuery = useYomiriStore((s) => s.searchQuery);
  const appInfo = useYomiriStore((s) => s.appInfo);
  const restorePhase = useLibraryLifecycle(appInfo?.platform);
  const restoring = restorePhase !== "idle";
  const books = useYomiriStore((s) => s.books);
  const deletedBooks = useYomiriStore((s) => s.deletedBooks);
  const shelfBooks = useYomiriStore((s) => s.shelfBooks);
  const shelves = useYomiriStore((s) => s.shelves);
  const progressByBookId = useYomiriStore((s) => s.progressByBookId);
  const openTabs = useYomiriStore((s) => s.openTabs);
  const activeTabId = useYomiriStore((s) => s.activeTabId);
  const journeyOpen = useYomiriStore((s) => s.activeNav === "stats" && Boolean(s.journeyBookId));
  const importing = useYomiriStore((s) => s.importing);
  const statusMessage = useYomiriStore((s) => s.statusMessage);
  const syncConfigView = useYomiriStore((s) => s.syncConfigView);
  const syncing = useYomiriStore((s) => s.syncing);
  const metadataModalBook = useYomiriStore((s) => s.metadataModalBook);
  const kindleModalBook = useYomiriStore((s) => s.kindleModalBook);

  const bootstrap = useYomiriStore((s) => s.bootstrap);
  const cycleTheme = useYomiriStore((s) => s.cycleTheme);
  const setTheme = useYomiriStore((s) => s.setTheme);
  const updateSettings = useYomiriStore((s) => s.updateSettings);
  const addGlobalNoteTag = useYomiriStore((s) => s.addGlobalNoteTag);
  const refreshCustomFonts = useYomiriStore((s) => s.refreshCustomFonts);
  const refreshLibrary = useYomiriStore((s) => s.refreshLibrary);
  const setActiveNav = useYomiriStore((s) => s.setActiveNav);
  const selectShelf = useYomiriStore((s) => s.selectShelf);
  const toggleSidebar = useYomiriStore((s) => s.toggleSidebar);
  const setViewMode = useYomiriStore((s) => s.setViewMode);
  const setCoverSize = useYomiriStore((s) => s.setCoverSize);
  const setSortBy = useYomiriStore((s) => s.setSortBy);
  const setStatusFilter = useYomiriStore((s) => s.setStatusFilter);
  const commandPaletteOpen = useYomiriStore(s => s.commandPaletteOpen);
  const setCommandPaletteOpen = useYomiriStore((s) => s.setCommandPaletteOpen);
  const setSearchQuery = useYomiriStore((s) => s.setSearchQuery);
  const setActiveTab = useYomiriStore((s) => s.setActiveTab);
  const setStatusMessage = useYomiriStore((s) => s.setStatusMessage);
  const handleSyncEvent = useYomiriStore((s) => s.handleSyncEvent);
  const runSyncNow = useYomiriStore((s) => s.runSyncNow);
  const setMetadataModalBook = useYomiriStore((s) => s.setMetadataModalBook);
  const setKindleModalBook = useYomiriStore((s) => s.setKindleModalBook);
  const applyUpdatedBook = useYomiriStore((s) => s.applyUpdatedBook);
  const importViaDialog = useYomiriStore((s) => s.importViaDialog);
  const importPaths = useYomiriStore((s) => s.importPaths);
  const openBookInTab = useYomiriStore((s) => s.openBookInTab);
  const openBookAtLocation = useYomiriStore((s) => s.openBookAtLocation);
  const closeBookTab = useYomiriStore((s) => s.closeBookTab);
  const toggleFavorite = useYomiriStore((s) => s.toggleFavorite);
  const togglePinned = useYomiriStore((s) => s.togglePinned);
  const setBookReadStatus = useYomiriStore((s) => s.setBookReadStatus);
  const exportHdzPackage = useYomiriStore((s) => s.exportHdzPackage);
  const moveToTrash = useYomiriStore((s) => s.moveToTrash);
  const restoreFromTrash = useYomiriStore((s) => s.restoreFromTrash);
  const [selectingBooks, setSelectingBooks] = useState(false);
  const addShelf = useYomiriStore((s) => s.addShelf);
  const removeShelf = useYomiriStore((s) => s.removeShelf);
  const addBookToShelf = useYomiriStore((s) => s.addBookToShelf);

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
              tr(
                'Paket .hdz "{0}" diimpor ({1} catatan, {2} bookmark, {3} kosakata).',
                report.book_title,
                rep.imported_notes,
                rep.imported_bookmarks,
                rep.imported_vocab,
              ),
            );
          }
        } catch (err) {
          setStatusMessage(tr("Gagal memeriksa paket .hdz: {0}", String(err)));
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
        tr(
          'Paket .hdz "{0}" diimpor ({1} catatan, {2} bookmark, {3} kosakata).',
          report.book_title,
          rep.imported_notes,
          rep.imported_bookmarks,
          rep.imported_vocab,
        ),
      );
    } catch (err) {
      setStatusMessage(tr("Gagal mengimpor paket .hdz: {0}", String(err)));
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
            tr(
              'Impor paket .hdz "{0}" dilewati (duplikat MD5).',
              current.book_title,
            ),
          );
        } else {
          setStatusMessage(
            tr(
              "Paket .hdz digabungkan: +{0} catatan, +{1} bookmark, +{2} kosakata ({3} duplikat dilewati).",
              rep.imported_notes,
              rep.imported_bookmarks,
              rep.imported_vocab,
              rep.skipped_duplicates,
            ),
          );
        }
      } catch (err) {
        setStatusMessage(tr("Gagal mengimpor paket .hdz: {0}", String(err)));
      } finally {
        setPendingHdzConflicts((prev) => prev.slice(1));
        setResolvingHdz(false);
      }
    },
    [pendingHdzConflicts, refreshLibrary, resolvingHdz, setStatusMessage],
  );

  const [appBootReady, setAppBootReady] = useState(false);
  const [showSplash, setShowSplash] = useState(true);

  // Phase 5: App Lock state (startup lock + inactivity auto-lock)
  const [appLockStatus, setAppLockStatus] = useState(initialLock);
  const [appLocked, setAppLocked] = useState(false);
  useLayoutEffect(() => {
    // A native modal sits above even the lock overlay. Dismiss it before paint.
    if (appLocked) releaseIdleResources();
    if (appLocked) document.querySelector<HTMLDialogElement>("dialog.hr-quote-dialog[open]")?.close();
  }, [appLocked]);
  const lastActivityRef = useRef<number>(Date.now());

  useEffect(() => {
    let active = true;
    void bootstrap().finally(() => {
      if (active) setAppBootReady(true);
    });
    return () => {
      active = false;
    };
  }, [bootstrap]);

  useEffect(() => {
    if (appBootReady && appInfo && !appLocked && takeRestoreNotice()) {
      setStatusMessage(tr("Perpustakaan berhasil dipulihkan."));
    }
  }, [appBootReady, appInfo, appLocked, setStatusMessage]);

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
    events.forEach((ev) =>
      window.addEventListener(ev, touch, { passive: true }),
    );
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

  // Personal sync status
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let unlistenSync: (() => void) | null = null;

    void onSyncUpdated((payload) => {
      if (!disposed) void handleSyncEvent(payload);
    }).then((fn) => {
      if (disposed) fn();
      else unlistenSync = fn;
    });

    return () => {
      disposed = true;
      unlistenSync?.();
    };
  }, [handleSyncEvent]);

  // Native OS Drag-and-Drop file import via Tauri v2 Webview events
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let unlisten: (() => void) | null = null;

    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (disposed || librarySession.busy()) return;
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
              tr(
                "Format berkas belum didukung. Pilih buku EPUB, PDF, MOBI, AZW3, DOCX, DOC, RTF, TXT, MD, HTML, FB2, komik, DjVu, XPS, OFD, PPTX, atau arsip HDZ.",
              ),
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
  const discoveryPage=useDiscovery(s=>s.page);
  const discovering=!!(discoveryPage||searchQuery.trim())&&activeNav!=="trash";
  useEffect(()=>{
    if (appLocked) {
      stopTransfers();
      clearDiscovery();
    }
  }, [appLocked]);
  useEffect(() => {
    if (!appLocked) void refreshOptions();
  }, [appLocked, books]);
  useEffect(()=>{closeDiscovery();setMobileSearchOpen(false)},[activeNav,activeShelfId]);
  const hasBackLayer =
    selectingBooks ||
    discovering ||
    Boolean(metadataModalBook) ||
    Boolean(kindleModalBook) ||
    Boolean(activeHdzConflict) ||
    mobileDrawerOpen ||
    mobileSearchOpen ||
    journeyOpen ||
    activeTabId !== "library";

  const pushedBackSentinelRef = useRef(false);
  useEffect(() => {
    if (!isMobile) return;
    if (hasBackLayer && !pushedBackSentinelRef.current) {
      window.history.pushState({ yomiriBack: true }, "");
      pushedBackSentinelRef.current = true;
    } else if (!hasBackLayer) {
      pushedBackSentinelRef.current = false;
    }
  }, [hasBackLayer, isMobile, activeTabId, journeyOpen]);

  useEffect(() => {
    if (!isMobile) return;
    const onPop = () => {
      if (librarySession.busy()) {
        window.history.pushState({ yomiriBack: true }, "");
        return;
      }
      const card = document.querySelector<HTMLDialogElement>("dialog.hr-quote-dialog[open]");
      if (card) {
        window.history.pushState({ yomiriBack: true }, "");
        card.dispatchEvent(new Event("cancel", { cancelable: true }));
        return;
      }
      if (metadataModalBook) {
        setMetadataModalBook(null);
      } else if (kindleModalBook) {
        setKindleModalBook(null);
      } else if (activeHdzConflict && !resolvingHdz) {
        setPendingHdzConflicts((prev) => prev.slice(1));
      } else if (mobileDrawerOpen) {
        setMobileDrawerOpen(false);
      } else if (activeTabId !== "library") {
        setActiveTab("library");
      } else if (mobileSearchOpen || discovering) {
        closeDiscovery();
        setMobileSearchOpen(false);
      } else if (journeyOpen) {
        useYomiriStore.getState().showJourney(null);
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
    discovering,
    journeyOpen,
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
    if (activeNav === "trash") return deletedBooks.filter(b=>[b.title,b.author,b.isbn].join(" ").toLowerCase().includes(searchQuery.trim().toLowerCase()));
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
  }, [activeNav, activeShelfId, books, deletedBooks, shelfBooks, searchQuery]);

  const displayedBooks = useMemo(() => {
    let list = baseBooks;
    if (activeNav !== "trash" && statusFilter !== "all") {
      list = list.filter((b) => {
        const progress = progressByBookId[b.id];
        if (statusFilter === "unread") return !progress;
        if (statusFilter === "finished") return Boolean(progress?.cycle?.finished_at);
        return Boolean(progress && !progress.cycle?.finished_at);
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
          return x.title.localeCompare(y.title, appLocale, {
            sensitivity: "base",
          });
        case "author":
          return x.author.localeCompare(y.author, appLocale, {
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
    appLocale,
    activeNav,
    activeShelfId,
    statusFilter,
    sortBy,
    progressByBookId,
  ]);

  const protocolOrigin = appInfo?.protocol_origin ?? "http://yomiri.localhost";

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
        const { generateMissingPdfCover } = await import(
          "./lib/pdfCoverGenerator"
        );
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
        const url = buildYomiriUrl(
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
      ? tr("Sampah kosong")
      : searchQuery.trim()
        ? tr("Tidak ada hasil untuk “{0}”", searchQuery.trim())
        : activeNav === "favorites"
          ? tr("Belum ada buku favorit")
          : activeNav === "recent"
            ? tr("Belum ada riwayat bacaan")
            : activeShelfId
              ? tr("Rak ini masih kosong")
              : tr("Perpustakaan Anda masih kosong");
  const emptyHint =
    activeNav === "trash"
      ? tr("Buku yang Anda hapus akan muncul di sini sebelum dihapus permanen.")
      : searchQuery.trim()
        ? tr("Coba kata kunci lain, atau hapus pencarian.")
        : activeNav === "favorites"
          ? tr("Tandai buku dengan ikon hati lewat menu ••• pada sampulnya.")
          : activeNav === "recent"
            ? tr("Buku yang Anda buka akan tampil di sini.")
            : activeShelfId
              ? tr("Tambahkan buku ke rak ini lewat menu ••• pada sampulnya.")
              : isMobile
                ? tr(
                    "Ketuk tombol Impor di kanan atas untuk menambahkan buku pertama Anda.",
                  )
                : tr(
                    "Seret berkas ke jendela ini, atau impor buku pertama Anda.",
                  );

  const activeMobileTitle = activeShelfId
    ? shelves.find((s) => s.id === activeShelfId)?.name || tr("Rak")
    : activeNav === "notes"
      ? tr("Catatan")
      : activeNav === "trash"
        ? tr("Sampah")
        : activeNav === "favorites"
          ? tr("Favorit")
          : activeNav === "recent"
            ? tr("Terakhir Dibaca")
            : "Yomiri";

  const MOBILE_BOTTOM_NAV: {
    id: NavSection | "menu";
    label: string;
    icon: React.ReactNode;
    active: boolean;
  }[] = [
    {
      id: "all",
      label: tr("Buku"),
      icon: <Library className="h-[19px] w-[19px]" />,
      active:
        Boolean(activeShelfId) ||
        activeNav === "all" ||
        activeNav === "recent" ||
        activeNav === "favorites",
    },
    {
      id: "notes",
      label: tr("Catatan"),
      icon: <Highlighter className="h-[19px] w-[19px]" />,
      active: !activeShelfId && activeNav === "notes",
    },
    {
      id: "vocab",
      label: tr("Kosakata"),
      icon: <BookMarked className="h-[19px] w-[19px]" />,
      active: !activeShelfId && activeNav === "vocab",
    },
    {
      id: "catalog",
      label: tr("Katalog"),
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

  const renderBook = (book: (typeof displayedBooks)[number], _index: number, confirmPurge: () => void) => (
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
      onReadStatus={(id, status) => void setBookReadStatus(id, status)}
      onEditMetadata={(b) => setMetadataModalBook(b)}
      onSendToKindle={(b) => setKindleModalBook(b)}
      onExportHdz={(id) => void exportHdzPackage(id)}
      onMoveToTrash={(id) => void moveToTrash(id)}
      onRestore={(id) => void restoreFromTrash(id)}
      onDeletePermanent={confirmPurge}
      onAssignShelf={(sid, bid) => void addBookToShelf(sid, bid)}
    />
  );

  if (appBootReady && !appInfo) {
    return (
      <main className="flex h-full flex-col items-center justify-center gap-3">
        <p role="alert">{tr("Perpustakaan belum bisa dimuat.")}</p>
        <button className="hr-btn hr-btn-primary" onClick={() => window.location.reload()}>
          {tr("Coba lagi")}
        </button>
      </main>
    );
  }

  return (
    <>
    <div
      inert={restoring || !appInfo}
      className="hr-safe-top hr-safe-bottom hr-safe-x relative flex h-full w-full flex-col select-none"
      style={{ backgroundColor: "var(--hr-bg)", color: "var(--hr-text)" }}
    >
      {/* Dynamic Custom Local Fonts & Global User CSS Injection */}
      {customFontsCss && (
        <style data-yomiri-custom-fonts="true">{customFontsCss}</style>
      )}
      {settings.custom_app_css && (
        <style data-yomiri-app-css="true">{settings.custom_app_css}</style>
      )}
      {settings.custom_book_css && (
        <style data-yomiri-global-book-css="true">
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
              {tr("Lepaskan berkas untuk menambahkannya ke perpustakaan")}
            </div>
            <div className="text-xs" style={{ color: "var(--hr-text-muted)" }}>
              {tr(
                "EPUB · PDF · MOBI/AZW3 · DOCX · RTF · Komik · DjVu · XPS · PPTX · TXT · HDZ",
              )}
            </div>
          </div>
        </div>
      )}

      {/* Header (hidden on mobile when actively reading so Reader owns full immersive screen) */}
      {isMobile &&
      !activeBookTab &&
      (showGridChrome || activeNav === "notes") ? (
        <header className="shrink-0">
          {mobileSearchOpen && showGridChrome ? (
            <div className="flex h-14 items-center gap-2 px-3">
              <button
                type="button"
                onClick={() => {
                  setMobileSearchOpen(false);
                  closeDiscovery();
                }}
                title={tr("Tutup pencarian")}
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
                  maxLength={200} value={searchQuery}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && !e.nativeEvent.isComposing && discovering)
                      document.querySelector<HTMLButtonElement>(".hr-discovery [data-result]")?.click();
                  }}
                  onChange={(e) => void setSearchQuery(e.target.value)}
                  placeholder={tr("Cari judul, penulis…")}
                  className="min-w-0 flex-1 bg-transparent text-[14px] outline-none placeholder:text-[var(--hr-text-faint)]"
                  style={{ color: "var(--hr-text)" }}
                />
                {searchQuery && (
                  <button
                    type="button"
                    onClick={() => void setSearchQuery("")}
                    style={{ color: "var(--hr-text-faint)" }}
                    title={tr("Hapus")}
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
                  activeMobileTitle === "Yomiri"
                    ? "inline-flex min-w-0 items-center gap-2 truncate text-[23px] leading-none italic"
                    : "min-w-0 truncate text-[19px] font-semibold leading-none"
                }
                style={
                  activeMobileTitle === "Yomiri"
                    ? {
                        fontFamily:
                          '"Iowan Old Style", "Palatino Linotype", Palatino, Georgia, serif',
                        letterSpacing: "-0.02em",
                        color: "var(--hr-text)",
                      }
                    : { color: "var(--hr-text)" }
                }
              >
                {activeMobileTitle === "Yomiri" && (
                  <BrandMark theme={theme} size={26} />
                )}
                <span className="truncate">{activeMobileTitle}</span>
              </button>

              {showGridChrome && (
                <div className="flex shrink-0 items-center gap-0.5">
                  <button
                    type="button"
                    onClick={() => setMobileSearchOpen(true)}
                    title={tr("Cari buku")}
                    className="hr-icon-btn"
                    style={{ width: 40, height: 40 }}
                  >
                    <Search className="h-[19px] w-[19px]" />
                  </button>
                  {syncActive && activeNav === "all" && !activeShelfId && (
                    <button
                      type="button"
                      disabled={syncing}
                      onClick={() => void runSyncNow()}
                      title={
                        syncCfg?.last_sync_status || tr("Sinkronkan sekarang")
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
                  )}
                  {activeNav === "all" && !activeShelfId && (
                    <div ref={importRef} className="relative ml-1">
                      <button
                        type="button"
                        disabled={importing}
                        onClick={() => setImportMenuOpen((v) => !v)}
                        className="hr-btn-primary-sm h-9 px-3 text-[12.5px] disabled:opacity-60"
                        title={tr("Impor buku atau paket .hdz")}
                      >
                        <Plus className="h-4 w-4" />
                        <span>{importing ? "…" : tr("Impor")}</span>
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
                            {tr("Impor buku")}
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
                            {tr("Impor paket .hdz")}
                          </button>
                        </div>
                      )}
                    </div>
                  )}
                </div>
              )}
            </div>
          )}
        </header>
      ) : !isMobile ? (
        <header className="flex h-14 shrink-0 items-center gap-3 px-3">
          <button
            type="button"
            onClick={toggleSidebar}
            title={tr("Tampilkan / sembunyikan sidebar")}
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
            title={tr("Ke Pustaka")}
          >
            <BrandMark theme={theme} size={28} />
            <span>Yomiri</span>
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
                {tr("Pustaka")}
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
                      color: isActive
                        ? "var(--hr-text)"
                        : "var(--hr-text-muted)",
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
                      title={tr("Tutup tab")}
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
                  maxLength={200} value={searchQuery}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && !e.nativeEvent.isComposing && discovering)
                      document.querySelector<HTMLButtonElement>(".hr-discovery [data-result]")?.click();
                  }}
                  onChange={(e) => void setSearchQuery(e.target.value)}
                  placeholder={tr("Cari buku, catatan, atau kata")}
                  className="min-w-0 flex-1 bg-transparent text-[14px] outline-none placeholder:text-[var(--hr-text-faint)]"
                  style={{ color: "var(--hr-text)" }}
                />
                {searchQuery && (
                  <button
                    type="button"
                    onClick={() => void setSearchQuery("")}
                    style={{ color: "var(--hr-text-faint)" }}
                    title={tr("Hapus pencarian")}
                  >
                    <X className="h-4 w-4" />
                  </button>
                )}
              </label>
            )}
          </div>

          <div className="flex shrink-0 items-center gap-1">
            {showGridChrome && !discovering && (
              <div ref={sortRef} className="relative">
                <button
                  type="button"
                  onClick={() => setSortOpen((v) => !v)}
                  title={tr("Urutkan")}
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
                        {tr(opt.label)}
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
                  ? syncCfg?.last_sync_status || tr("Sinkronkan sekarang")
                  : tr("Atur Penyimpanan")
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
              title={tr("Palet perintah (Ctrl+K)")}
              className="hr-icon-btn"
              style={{ width: 38, height: 38 }}
            >
              <Command className="h-5 w-5" />
            </button>

            {appLockStatus?.enabled && appLockStatus.has_secret && (
              <button
                type="button"
                onClick={() => setAppLocked(true)}
                title={tr("Kunci aplikasi sekarang")}
                className="hr-icon-btn"
                style={{ width: 38, height: 38 }}
              >
                <Lock className="h-[18px] w-[18px]" />
              </button>
            )}

            <button
              type="button"
              onClick={cycleTheme}
              title={tr("Tema: {0} (klik untuk mengganti)", themeLabel)}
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
                {importing ? tr("Mengimpor…") : tr("Impor")}
              </button>
              <button
                type="button"
                onClick={() => setImportMenuOpen((v) => !v)}
                title={tr("Opsi impor")}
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
                    {tr("Impor buku")}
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
                    {tr("Impor paket .hdz")}
                  </button>
                </div>
              )}
            </div>
          </div>
        </header>
      ) : null}

      {appBootReady && !appLocked && appLockStatus && <UpdateNotice />}

      {/* Reader or Library */}
      {activeBookTab ? (
        <Suspense
          fallback={
            <div
              role="status"
              className="grid flex-1 place-items-center text-sm text-[var(--hr-text-muted)]"
            >
              {tr("Membuka buku…")}
            </div>
          }
        >
          <ReaderWorkspace
            key={activeBookTab.bookId}
            tab={activeBookTab}
            suspended={appLocked || commandPaletteOpen || mobileDrawerOpen || mobileSearchOpen || Boolean(metadataModalBook || kindleModalBook || activeHdzConflict)}
            webSearchUrl={settings.web_search_url}
          />
        </Suspense>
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
                      <span className="flex-1 truncate">{tr(item.label)}</span>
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
                  <span className="min-w-0 flex-1 truncate">
                    {tr("Rak Buku")}
                  </span>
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
                            title={tr("Hapus rak")}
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
                          placeholder={tr("Nama rak")}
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
                        <span className="min-w-0 flex-1 truncate">
                          {tr("Rak Baru")}
                        </span>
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
                        {tr(item.label)}
                      </span>
                    </button>
                  );
                })}
              </div>
            </aside>
          )}

          <main className="flex min-w-0 flex-1 flex-col overflow-hidden">
            {/* Compact Mobile Bookshelf Sub-Bar */}
            {isMobile && showGridChrome && !discovering && (
              <div className="flex shrink-0 items-center justify-between gap-2 px-4 pt-1 pb-2">
                <div className="flex min-w-0 items-center gap-2">
                  <span
                    className="shrink-0 text-[12px] tabular-nums"
                    style={{ color: "var(--hr-text-muted)" }}
                  >
                    {countLabel("buku", displayedBooks.length)}
                  </span>
                  {activeNav !== "trash" && (
                    <select
                      value={statusFilter}
                      onChange={(e) =>
                        setStatusFilter(e.target.value as LibraryStatusFilter)
                      }
                      title={tr("Filter status baca")}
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
                          {tr(opt.label)}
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
                      title={tr("Urutkan")}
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
                            {tr(opt.label)}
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
                        ? tr("Ganti ke tampilan daftar")
                        : tr("Ganti ke tampilan sampul")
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

            <Suspense fallback={<p className="p-5 text-sm" role="status">{tr("Memuat…")}</p>}>
            {appLocked?null:activeNav === "notes" && !activeShelfId ? (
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
                onOpenBook={(bid,example) => example ? void openBookAtLocation(bid,{chapterIndex:example.chapter,example:example.anchor}):void openBookInTab(bid)}
                onStatus={(msg) => setStatusMessage(msg)}
              />
            ) : activeNav === "catalog" && !activeShelfId ? (
              <OpdsCatalogWorkspace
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
              <StorageWorkspace />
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
            ) : discovering ? <DiscoveryWorkspace/> : displayedBooks.length === 0 ? (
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
                {activeNav==="all"&&<button className="hr-pill-btn mb-3" onClick={()=>setActiveNav("catalog")}>{tr("Jelajahi katalog")}</button>}
                <h1 className="text-lg font-semibold">{emptyTitle}</h1>
                <p
                  className="mt-1.5 max-w-sm text-sm leading-relaxed"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  {emptyHint}
                </p>
                {!isMobile &&
                  activeNav !== "trash" &&
                  !searchQuery.trim() &&
                  !activeShelfId &&
                  activeNav === "all" && (
                    <button
                      type="button"
                      onClick={() => void importViaDialog()}
                      className="hr-btn-primary mt-6"
                    >
                      <FilePlus2 className="h-4 w-4" />
                      {tr("Impor buku")}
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
                {settings.show_continue_reading !== false && activeNav === "all" &&
                  !activeShelfId && !searchQuery.trim() && statusFilter === "all" && <ContinueReading />}
                <BookCollection
                  key={JSON.stringify([activeNav, activeShelfId, statusFilter, searchQuery])}
                  tools={activeNav === "all" && <LibraryTools />}
                  books={displayedBooks}
                  compact={viewMode === "list"}
                  onSelecting={setSelectingBooks}
                  source={activeShelfId ?? undefined}
                  trash={activeNav === "trash"}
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
                  {renderBook}
                </BookCollection>
              </div>
            )}

            </Suspense>

            {!isMobile && showGridChrome && !discovering && (
              <div className="flex h-12 shrink-0 items-center justify-end gap-5 px-6">
                <input
                  type="range"
                  min={110}
                  max={230}
                  step={2}
                  value={coverSize}
                  onChange={(e) => setCoverSize(Number(e.target.value))}
                  title={tr("Ukuran sampul")}
                  className="w-28"
                  disabled={viewMode !== "grid"}
                  style={{ opacity: viewMode === "grid" ? 1 : 0.35 }}
                />
                <span
                  className="text-[13px] tabular-nums"
                  style={{ color: "var(--hr-text-muted)" }}
                >
                  Total {countLabel("buku", displayedBooks.length)}
                </span>
                {activeNav !== "trash" && (
                  <select
                    value={statusFilter}
                    onChange={(e) =>
                      setStatusFilter(e.target.value as LibraryStatusFilter)
                    }
                    title={tr("Filter status baca")}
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
                        {tr(opt.label)}
                      </option>
                    ))}
                  </select>
                )}
                <div className="flex items-center gap-0.5">
                  {(
                    [
                      {
                        id: "grid",
                        title: tr("Tampilan sampul"),
                        Icon: LayoutGrid,
                      },
                      {
                        id: "card",
                        title: tr("Tampilan kartu"),
                        Icon: LayoutList,
                      },
                      { id: "list", title: tr("Tampilan daftar"), Icon: List },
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
          className="grid shrink-0 grid-cols-5 border-t"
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
                color: item.active ? "var(--hr-text)" : "var(--hr-text-muted)",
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
                <BrandMark theme={theme} size={26} />
                <span>Yomiri</span>
              </span>
              <button
                type="button"
                onClick={() => setMobileDrawerOpen(false)}
                className="hr-icon-btn"
                style={{ width: 36, height: 36 }}
                title={tr("Tutup menu")}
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
                    <span className="flex-1 truncate">{tr(item.label)}</span>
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
                <span className="flex-1">{tr("Rak Buku")}</span>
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
                          title={tr("Hapus rak")}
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
                        placeholder={tr("Nama rak")}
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
                      {tr("Rak Baru")}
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
                  {tr("Sedang Dibuka")}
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
                      title={tr("Tutup")}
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
                  <span>{tr("Kunci Aplikasi")}</span>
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
                    <span className="min-w-0 flex-1 truncate">
                      {tr(item.label)}
                    </span>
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
                <span>{tr("Buku ini sudah ada")}</span>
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
                “{activeHdzConflict.book_title}
                {tr("” sudah ada di perpustakaan")}
                {activeHdzConflict.existing_book_title
                  ? tr(" sebagai “{0}”", activeHdzConflict.existing_book_title)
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
                {tr("Isi paket:")}{" "}
                <strong>{activeHdzConflict.notes_count}</strong>{" "}
                {tr("catatan & sorotan,")}{" "}
                <strong>{activeHdzConflict.bookmarks_count}</strong>{" "}
                {tr("bookmark,")}{" "}
                <strong>{activeHdzConflict.vocab_count}</strong>{" "}
                {tr("kosakata.")}
              </div>
              <p className="text-xs" style={{ color: "var(--hr-text-faint)" }}>
                {tr(
                  "Gabungkan untuk menambahkan anotasi tanpa duplikasi, atau lewati untuk membatalkan impor paket ini.",
                )}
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
                {tr("Lewati")}
              </button>
              <button
                type="button"
                disabled={resolvingHdz}
                onClick={() => void handleResolveHdzConflict("merge")}
                className="hr-btn-primary disabled:opacity-60"
                style={{ height: 36 }}
              >
                {resolvingHdz ? tr("Menggabungkan…") : tr("Gabungkan")}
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
        lockEnabled={Boolean(
          appLockStatus?.enabled && appLockStatus.has_secret,
        )}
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
    {restoring && (
      <div
        role="status"
        className="fixed inset-0 z-[10000] flex items-center justify-center"
        style={{ backgroundColor: "var(--hr-bg)", color: "var(--hr-text)" }}
      >
        {restorePhase === "reloading" ? (
          <div className="flex flex-col items-center gap-3">
            <p>{tr("Perpustakaan berhasil dipulihkan.")}</p>
            <button className="hr-btn hr-btn-primary" onClick={() => window.location.reload()}>
              {tr("Muat ulang perpustakaan")}
            </button>
          </div>
        ) : tr("Memulihkan perpustakaan…")}
      </div>
    )}
    </>
  );
}

export default App;
